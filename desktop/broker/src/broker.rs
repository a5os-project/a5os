//! Admission, permission and execution of every call.
use crate::{
    NAME, PATH,
    bridge::{Answer, Bridge, Question, Window, refusal},
    caller::{self, Identity},
    changes::Changes,
    files,
    grants::{Grant, Grants},
    settings,
};
use a5os_actions::{
    Action, Caller, Change, Client, Code, Error, Result, SettingValue, StepDescription, StepResult,
    parse_plan, parse_reviewed, plain, scope_title, valid_request,
};
use futures_util::lock::Mutex;
use gio::{glib, prelude::*};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

const IDLE: Duration = Duration::from_secs(30);
const LAST_CALLS: Duration = Duration::from_millis(200);
const MAX_PER_CLIENT: usize = 4;
const MAX_CALLS: usize = 16;
/// Most of the 64 KiB that a result may have. The rest is for its other fields.
const MAX_ROWS: usize = 63 * 1024;
const MAX_WINDOWS: usize = 64;
const MAX_TITLE: usize = 200;

pub struct Broker {
    bus: gio::DBusConnection,
    bridge: Bridge,
    grants: Grants,
    changes: Changes,
    /// One change or undo at a time, so each sees the value it replaces.
    changing: Mutex<()>,
    running: RefCell<Vec<Rc<Running>>>,
    /// One question per client at a time. Parallel first calls share an answer.
    asking: RefCell<HashMap<Client, Weak<Mutex<()>>>>,
    active: Cell<usize>,
    timer: Cell<Option<glib::SourceId>>,
    main: glib::MainLoop,
    /// The bus name, until the broker decides to stop.
    owner: Cell<Option<gio::OwnerId>>,
}

struct Running {
    sender: String,
    request: String,
    /// `None` for a plan from Start, which needs no permission.
    client: Option<Client>,
    scope: RefCell<Option<String>>,
    cancel: gio::Cancellable,
    /// The person blocked its client. It hears of an ordinary refusal.
    refused: Cell<bool>,
    watch: Cell<Option<gio::WatcherId>>,
}

struct Approval {
    /// The person answered just now.
    asked: bool,
    /// The exact file that they saw.
    file: Option<files::Target>,
}

/// Keeps the broker alive while a method runs.
pub struct Active(Rc<Broker>);

impl Drop for Active {
    fn drop(&mut self) {
        self.0.active.set(self.0.active.get() - 1);
        self.0.idle();
    }
}

/// Takes the call off the list however it ends.
struct Ticket(Rc<Broker>, Rc<Running>);

impl Drop for Ticket {
    fn drop(&mut self) {
        if let Some(watch) = self.1.watch.take() {
            gio::bus_unwatch_name(watch);
        }
        self.0
            .running
            .borrow_mut()
            .retain(|call| !Rc::ptr_eq(call, &self.1));
    }
}

impl Broker {
    pub fn new(bus: gio::DBusConnection, main: glib::MainLoop) -> Rc<Self> {
        Rc::new(Self {
            bridge: Bridge(bus.clone()),
            grants: Grants::new(&glib::user_state_dir(), &glib::user_runtime_dir()),
            changes: Changes::new(&glib::user_runtime_dir()),
            changing: Mutex::default(),
            bus,
            running: RefCell::default(),
            asking: RefCell::default(),
            active: Cell::default(),
            timer: Cell::default(),
            main,
            owner: Cell::default(),
        })
    }

    pub fn own(self: &Rc<Self>, name: gio::OwnerId) {
        self.owner.set(Some(name));
        self.idle();
    }

    pub fn active(self: &Rc<Self>) -> Active {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
        self.active.set(self.active.get() + 1);
        Active(self.clone())
    }

    /// Stop after a quiet period. Release the name first, so that later calls
    /// start another broker, then answer those that had already arrived.
    fn idle(self: &Rc<Self>) {
        if self.active.get() > 0 {
            return;
        }
        let owner = self.owner.take();
        let wait = if owner.is_some() { IDLE } else { LAST_CALLS };
        self.owner.set(owner);
        let broker = self.clone();
        let timer = glib::timeout_add_local_once(wait, move || {
            broker.timer.take();
            match broker.owner.take() {
                Some(name) => {
                    gio::bus_unown_name(name);
                    broker.idle();
                }
                None => broker.main.quit(),
            }
        });
        if let Some(old) = self.timer.replace(Some(timer)) {
            old.remove();
        }
    }

    pub async fn dispatch(
        self: &Rc<Self>,
        sender: &str,
        method: &str,
        args: &glib::Variant,
    ) -> Result<Option<glib::Variant>> {
        // GDBus checks the argument types against the interface.
        let text = |index| args.child_get::<String>(index);
        match method {
            "Call" => {
                let result = self
                    .call(sender, &text(0), &text(1), &text(2), &text(3))
                    .await?;
                Ok(Some((result,).to_variant()))
            }
            "Describe" => {
                let steps = parse_plan(&text(0))?;
                let mut described = Vec::with_capacity(steps.len());
                for action in &steps {
                    described.push(describe(action).await?);
                }
                Ok(Some((json!(described).to_string(),).to_variant()))
            }
            "RunReviewed" => {
                let results = self.run_reviewed(sender, &text(0), &text(1)).await?;
                Ok(Some((json!(results).to_string(),).to_variant()))
            }
            "Cancel" => {
                let request = text(0);
                self.cancel(|call| call.sender == sender && call.request == request);
                Ok(None)
            }
            "ListGrants" => {
                self.forget_stopped().await?;
                let rows: Vec<_> = self
                    .grants
                    .list()
                    .into_iter()
                    .map(|grant| (grant.id, grant.client, grant.scope, grant.created))
                    .collect();
                Ok(Some((rows,).to_variant()))
            }
            "Revoke" => {
                let id = text(0);
                if self.revoke(|grant| grant.id == id)? == 0 {
                    return Err(Error::new(Code::NotFound, "There is no such permission."));
                }
                Ok(None)
            }
            "RevokeAll" => {
                let client = text(0);
                if !client.is_empty() {
                    Client::parse(&client)?;
                }
                let matches = |name: &str| client.is_empty() || name == client;
                self.revoke(|grant| matches(&grant.client))?;
                // A question that is still open must not add one afterwards.
                self.cancel(|call| {
                    call.client
                        .as_ref()
                        .is_some_and(|c| matches(&c.to_string()))
                });
                Ok(None)
            }
            "ListChanges" => {
                let mut rows = vec![];
                for change in self.changes.list()? {
                    let problem = change.undo.problem().await;
                    let problem = problem.map(|error| error.message).unwrap_or_default();
                    rows.push((
                        change.id,
                        change.client,
                        change.summary,
                        change.time,
                        problem,
                    ));
                }
                Ok(Some((rows,).to_variant()))
            }
            "Undo" => {
                self.undo(&text(0)).await?;
                Ok(None)
            }
            _ => unreachable!("not in the interface"),
        }
    }

    fn emit(&self, destination: Option<&str>, name: &str, args: Option<&glib::Variant>) {
        let _ = self.bus.emit_signal(destination, PATH, NAME, name, args);
    }

    fn cancel(&self, matches: impl Fn(&Running) -> bool) {
        let calls: Vec<_> = self
            .running
            .borrow()
            .iter()
            .filter(|call| matches(call))
            .cloned()
            .collect();
        for call in calls {
            call.cancel.cancel();
        }
    }

    fn revoke(&self, matches: impl Fn(&Grant) -> bool) -> Result<usize> {
        let removed = self.grants.remove(matches)?;
        self.cancel(|call| {
            let scope = call.scope.borrow();
            call.client.as_ref().is_some_and(|client| {
                removed.iter().any(|grant| {
                    grant.client == client.to_string() && Some(&grant.scope) == scope.as_ref()
                })
            })
        });
        if !removed.is_empty() {
            self.emit(None, "GrantsChanged", None);
        }
        Ok(removed.len())
    }

    /// The person blocked a workspace. End all that it may do and is doing. The
    /// dialog refuses its later questions, so nothing here has to remember this.
    fn shut_out(&self, client: &Client) {
        let calls = self.running.borrow();
        for call in calls.iter().filter(|c| c.client.as_ref() == Some(client)) {
            call.refused.set(true);
        }
        drop(calls);
        // The waiting calls first, so that none of them adds a permission again.
        self.cancel(|call| call.client.as_ref() == Some(client));
        let name = client.to_string();
        if self.revoke(|grant| grant.client == name).is_err() {
            eprintln!("The permissions of a blocked workspace could not be removed.");
        }
    }

    /// A stopped workspace takes its permissions with it.
    async fn forget_stopped(&self) -> Result<()> {
        let mut runs = HashMap::new();
        for grant in self.grants.list() {
            if grant.invocation.is_some() && !runs.contains_key(&grant.client) {
                let run = caller::current_run(&self.bus, &grant.client).await;
                runs.insert(grant.client, run);
            }
        }
        self.revoke(|grant| {
            grant.invocation.is_some()
                && runs
                    .get(&grant.client)
                    .is_some_and(|run| *run != grant.invocation)
        })?;
        Ok(())
    }

    fn admit(
        self: &Rc<Self>,
        sender: &str,
        request: &str,
        client: Option<Client>,
    ) -> Result<Ticket> {
        if !valid_request(request) {
            return Err(Error::invalid("Invalid request ID."));
        }
        let running = self.running.borrow();
        if running
            .iter()
            .any(|call| call.sender == sender && call.request == request)
        {
            return Err(Error::invalid("This request ID is in use."));
        }
        let agents = || running.iter().filter(|call| call.client.is_some());
        let busy = if client.is_some() {
            let same = |call: &&Rc<Running>| call.client == client || call.sender == sender;
            agents().filter(same).count() >= MAX_PER_CLIENT || agents().count() >= MAX_CALLS
        } else {
            // Agents cannot use up the person's own turn.
            running.iter().any(|call| call.client.is_none())
        };
        if busy {
            return Err(Error::new(Code::Busy, "Too many calls are running."));
        }
        drop(running);
        let cancel = gio::Cancellable::new();
        let gone = cancel.clone();
        let watch = gio::bus_watch_name_on_connection(
            &self.bus,
            sender,
            gio::BusNameWatcherFlags::NONE,
            |_, _, _| {},
            move |_, _| gone.cancel(),
        );
        let call = Rc::new(Running {
            sender: sender.into(),
            request: request.into(),
            client,
            scope: RefCell::default(),
            cancel,
            refused: Cell::default(),
            watch: Cell::new(Some(watch)),
        });
        self.running.borrow_mut().push(call.clone());
        Ok(Ticket(self.clone(), call))
    }

    async fn call(
        self: &Rc<Self>,
        sender: &str,
        request: &str,
        client: &str,
        action: &str,
        arguments: &str,
    ) -> Result<String> {
        let client = Client::parse(client)?;
        let ticket = self.admit(sender, request, Some(client.clone()))?;
        // This stops the work before its next step as soon as the caller
        // cancels or leaves, even if the person says yes in the same moment.
        let result = gio::CancellableFuture::new(
            self.perform(&ticket.1, client, action, arguments),
            ticket.1.cancel.clone(),
        )
        .await
        .unwrap_or_else(|_| {
            Err(if ticket.1.refused.get() {
                refusal()
            } else {
                Error::new(Code::Cancelled, "The call was cancelled.")
            })
        })?;
        Ok(result.to_string())
    }

    async fn perform(
        self: &Rc<Self>,
        call: &Running,
        client: Client,
        action: &str,
        arguments: &str,
    ) -> Result<Value> {
        let identity = caller::identify(&self.bus, &call.sender, client).await?;
        let action = Action::parse(identity.caller, action, arguments)?;
        self.bridge.ready().await?;
        let approval = self.authorize(call, &identity, &action).await?;
        if approval.asked {
            // The screen can lock between the answer and this step.
            self.bridge.ready().await?;
        }
        let reviewed = approval.file.map(|file| file.identity);
        let work = self.run(&identity, &action, reviewed.as_deref());
        in_time(&action, work).await
    }

    /// Run a plan that the person approved in Start. There is no second
    /// question. Steps that finished are not rolled back.
    async fn run_reviewed(
        self: &Rc<Self>,
        sender: &str,
        request: &str,
        plan: &str,
    ) -> Result<Vec<StepResult>> {
        let ticket = self.admit(sender, request, None)?;
        let steps = parse_reviewed(plan)?;
        // Check once. The first step may already move the focus.
        caller::focused_launcher(&self.bus, sender).await?;
        let person = Identity::person();
        let mut results = Vec::with_capacity(steps.len());
        let mut failed = false;
        for (index, (action, file)) in steps.iter().enumerate() {
            let index = index as u32;
            if failed || ticket.1.cancel.is_cancelled() {
                results.push(StepResult::Skipped);
                self.progress(&ticket.1, index, "skipped");
                continue;
            }
            self.progress(&ticket.1, index, "running");
            let work = async {
                // Without it, nobody knows which file the person saw.
                if action.path().is_some() && file.is_none() {
                    return Err(Error::new(
                        Code::NotFound,
                        "This file was not reviewed. Ask again.",
                    ));
                }
                self.run(&person, action, file.as_deref()).await
            };
            results.push(match in_time(action, work).await {
                Ok(result) => {
                    self.progress(&ticket.1, index, "done");
                    StepResult::Done { result }
                }
                Err(error) => {
                    failed = true;
                    self.progress(&ticket.1, index, "failed");
                    StepResult::Failed {
                        error: error.code.id().into(),
                        message: error.message,
                    }
                }
            });
        }
        Ok(results)
    }

    /// Find an earlier permission, or ask.
    async fn authorize(
        &self,
        call: &Running,
        identity: &Identity,
        action: &Action,
    ) -> Result<Approval> {
        if let Some(path) = action.path() {
            files::check_request(path, identity.caller)?;
        }
        let file = match action {
            Action::FilesOpen { path } => Some(
                files::document(path, identity.caller, None)
                    .await
                    .map(|document| document.target),
            ),
            Action::RecognizeText { path, .. } => {
                Some(files::resolve(path, identity.caller, None).await)
            }
            _ => None,
        };
        // An error here would tell whether a file exists. A client that may
        // not see names gets it only after the person allowed the request.
        let file = match file {
            Some(Err(error)) if self.grants.allows(identity, "files.names") => return Err(error),
            Some(Err(error)) => {
                self.ask(call, identity, None, question(action, None).await?)
                    .await?;
                return Err(error);
            }
            Some(Ok(file)) => Some(file),
            None => None,
        };
        let scope = match (action, &file) {
            (Action::RecognizeText { .. }, Some(file)) => {
                let folder = file.path.parent().unwrap_or(&file.path).display();
                Some(format!("documents.text:{folder}"))
            }
            _ => action.id().scope().map(str::to_owned),
        };
        let asked = match &scope {
            Some(scope) if self.grants.allows(identity, scope) => false,
            _ => {
                let question = question(action, file.as_ref()).await?;
                self.ask(call, identity, scope.as_deref(), question).await?;
                true
            }
        };
        // Revoking the permission from here on stops the call.
        call.scope.replace(scope);
        Ok(Approval { asked, file })
    }

    async fn ask(
        &self,
        call: &Running,
        identity: &Identity,
        scope: Option<&str>,
        question: Question,
    ) -> Result<()> {
        let turn = self.turn(&identity.client);
        let _turn = turn.lock().await;
        // Another call may have asked the same in the meantime.
        if scope.is_some_and(|scope| self.grants.allows(identity, scope)) {
            return Ok(());
        }
        self.progress(call, 0, "waiting");
        if let Answer::Blocked = self.bridge.confirm(identity, question).await? {
            self.shut_out(&identity.client);
            return Err(refusal());
        }
        if let Some(scope) = scope
            && self.grants.add(identity, scope)
        {
            self.emit(None, "GrantsChanged", None);
        }
        Ok(())
    }

    fn turn(&self, client: &Client) -> Rc<Mutex<()>> {
        let mut asking = self.asking.borrow_mut();
        asking.retain(|_, turn| turn.strong_count() > 0);
        if let Some(turn) = asking.get(client).and_then(Weak::upgrade) {
            return turn;
        }
        let turn = Rc::new(Mutex::new(()));
        asking.insert(client.clone(), Rc::downgrade(&turn));
        turn
    }

    fn progress(&self, call: &Running, step: u32, state: &str) {
        self.emit(
            Some(&call.sender),
            "Progress",
            Some(&(call.request.as_str(), step, state).to_variant()),
        );
    }

    /// `reviewed` is the identity of the file that the person saw.
    async fn run(
        self: &Rc<Self>,
        identity: &Identity,
        action: &Action,
        reviewed: Option<&str>,
    ) -> Result<Value> {
        let caller = identity.caller;
        // Only the person's own plan may move the keyboard to another window.
        let focus = caller == Caller::Person;
        match action {
            Action::FilesSearch { query, limit } => files::search(&self.bus, query, *limit).await,
            Action::WindowsList => {
                let windows: Vec<Window> = self.bridge.call("ListWindows", None, 2000).await?;
                Ok(window_list(windows))
            }
            Action::WindowsAttention { id } => {
                self.shell("MarkWindow", (id,), "That window is no longer open.")
                    .await
            }
            Action::WindowsFocus { id } => {
                self.shell("ActivateWindow", (id,), "That window is no longer open.")
                    .await
            }
            Action::SettingsOpen { panel } => {
                let args = (panel.id, focus);
                self.shell("OpenSettings", args, "Settings could not open.")
                    .await
            }
            Action::SettingsSet(change) => {
                // A write that has started finishes and can be undone, even if
                // the caller leaves. Dropping the handle does not stop it.
                let (broker, active) = (self.clone(), self.active());
                let (client, change) = (identity.name(), change.clone());
                glib::spawn_future_local(async move {
                    let _active = active;
                    broker.change(&client, &change).await
                })
                .await
                .expect("the task is never aborted")
            }
            Action::FilesReveal { path } => {
                let target = files::resolve(path, caller, reviewed).await?;
                let args = (files::uri(&target.path), focus);
                self.shell("RevealFile", args, "The file manager is not available.")
                    .await
            }
            Action::AppsLaunch { app } => {
                self.shell("LaunchApp", (app, focus), "There is no such app.")
                    .await
            }
            Action::FilesOpen { path } => {
                // The app opens the path itself, a moment after this check. It is a
                // private copy if an agent could change the file until then.
                let document = files::document(path, caller, reviewed).await?;
                let uri = files::uri(&document.path);
                let args = (uri, document.content_type, focus);
                self.shell("OpenFile", args, "No app opens this kind of file.")
                    .await
            }
            Action::RecognizeText { path, page } => {
                let approved = reviewed.expect("resolved before asking");
                files::recognize(path, caller, approved, *page).await
            }
        }
    }

    async fn change(&self, client: &str, change: &Change) -> Result<Value> {
        let _turn = self.changing.lock().await;
        self.changes.list()?;
        let before = settings::current(change.setting).await?;
        let undo = settings::apply(change).await?;
        let changed = undo.is_some();
        if let Some(undo) = undo {
            let summary = match change.value {
                SettingValue::Switch(_) => change.title(),
                _ => format!("{} (from {before})", change.title()),
            };
            if let Err(error) = self.changes.add(client, summary, undo.clone()) {
                undo.run().await?;
                return Err(error);
            }
            self.emit(None, "ChangesChanged", None);
        }
        Ok(json!({"key": change.setting.key, "value": change.value, "changed": changed}))
    }

    async fn undo(&self, id: &str) -> Result<()> {
        let _turn = self.changing.lock().await;
        let changes = self.changes.list()?;
        let change = changes
            .iter()
            .find(|change| change.id == id)
            .ok_or_else(|| Error::new(Code::NotFound, "There is no such change."))?;
        change.undo.run().await?;
        self.changes.remove(id)?;
        self.emit(None, "ChangesChanged", None);
        Ok(())
    }

    async fn shell(&self, method: &str, args: impl ToVariant, failed: &str) -> Result<Value> {
        if self
            .bridge
            .call(method, Some(args.to_variant()), 5000)
            .await?
        {
            Ok(json!({}))
        } else {
            Err(Error::new(Code::NotFound, failed))
        }
    }
}

async fn in_time(action: &Action, work: impl Future<Output = Result<Value>>) -> Result<Value> {
    glib::future_with_timeout(action.id().deadline(), work)
        .await
        .unwrap_or_else(|_| Err(Error::new(Code::TimedOut, "The desktop took too long.")))
}

/// What the person sees. `file` is the real file behind the requested path.
async fn question(action: &Action, target: Option<&files::Target>) -> Result<Question> {
    let row = |label: &str, value: String| (label.to_owned(), value);
    let mut details = vec![];
    // Without the real folder there is nothing to remember.
    let grant = match action {
        Action::RecognizeText { .. } => target.is_some(),
        _ => action.id().scope().is_some(),
    };
    let file = target.map(|file| file.path.as_path()).or(action.path());
    match action {
        Action::SettingsSet(change) => {
            details.push(row("From", settings::current(change.setting).await?));
            details.push(row("To", change.setting.text(change.value)));
            if let Some(warning) = settings::warning(change).await {
                details.push(row("Warning", warning));
            }
        }
        Action::FilesOpen { .. } => {
            details.push(row("File", files::display(file.unwrap_or(Path::new("")))));
            if target.is_some_and(|file| file.copied) {
                details.push(row("Opens", "A read-only copy".into()));
            }
        }
        Action::RecognizeText { page, .. } => {
            let file = file.unwrap_or(Path::new(""));
            details.push(row("Folder", files::display(file.parent().unwrap_or(file))));
            details.push(row(
                "First request",
                format!("{}, page {page}", files::display(file)),
            ));
        }
        Action::AppsLaunch { app } => {
            details.push(row("First request", format!("Open {}", app_name(app))));
        }
        _ => details.push(row("First request", action.title())),
    }
    // The dialog escapes values, so names belong there and not in its title.
    let title = match action {
        Action::FilesOpen { .. } => "Open this file in its default app".into(),
        Action::RecognizeText { .. } => "Read text in the files of one folder".into(),
        _ => action
            .id()
            .scope()
            .map_or_else(|| action.title(), scope_title),
    };
    Ok(Question {
        title: format!("{title}?"),
        details,
        grant,
    })
}

/// The name in the menu, or the ID for an app that does not exist.
fn app_name(id: &str) -> String {
    gio::AppInfo::all()
        .iter()
        .find(|app| app.id().as_deref() == Some(id))
        .map_or_else(|| id.to_owned(), |app| app.name().into())
}

async fn describe(action: &Action) -> Result<StepDescription> {
    let (mut title, mut detail, mut warning) = (action.title(), String::new(), None);
    let mut file = None;
    match action {
        Action::SettingsSet(change) => {
            detail = format!("Now {}", settings::current(change.setting).await?);
            warning = settings::warning(change).await;
        }
        Action::AppsLaunch { app } => title = format!("Open {}", plain(&app_name(app))),
        Action::FilesOpen { path } => {
            file = Some(files::document(path, Caller::Person, None).await?.target);
        }
        Action::FilesReveal { path } => {
            file = Some(files::resolve(path, Caller::Person, None).await?);
        }
        _ => {}
    }
    if let Some(files::Target { path, copied, .. }) = &file {
        if *copied {
            warning =
                Some("Opens a read-only copy, because a workspace can change the original.".into());
        }
        detail = files::display(path.parent().unwrap_or(path));
        // A link can have any name. Say what it leads to.
        if action.path().and_then(Path::file_name) != path.file_name() {
            detail = files::display(path);
        }
    }
    Ok(StepDescription {
        title,
        detail: plain(&detail),
        tier: action.id().tier(),
        warning: warning.map(|text| plain(&text)),
        file: file.map(|file| file.identity),
    })
}

/// Drop rows from the end until the result fits. Returns whether any were.
pub fn fit(rows: &mut Vec<Value>) -> bool {
    let mut size = 0;
    let fitting = rows
        .iter()
        .take_while(|row| {
            size += row.to_string().len() + 1;
            size <= MAX_ROWS
        })
        .count();
    let cut = fitting < rows.len();
    rows.truncate(fitting);
    cut
}

fn window_list(windows: Vec<Window>) -> Value {
    let mut truncated = windows.len() > MAX_WINDOWS;
    let mut rows: Vec<_> = windows
        .into_iter()
        .take(MAX_WINDOWS)
        .map(
            |(id, app, app_name, mut title, workspace, focused, minimized)| {
                if let Some((end, _)) = title.char_indices().nth(MAX_TITLE) {
                    title.truncate(end);
                    truncated = true;
                }
                json!({"id": id, "app": app, "app_name": app_name, "title": title,
                    "workspace": workspace, "focused": focused, "minimized": minimized})
            },
        )
        .collect();
    truncated |= fit(&mut rows);
    json!({"windows": rows, "truncated": truncated})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_window_lists_are_marked() {
        let window = |title: &str| {
            let text = String::from;
            (
                text("k3f9-1"),
                text("a.desktop"),
                text("A"),
                text(title),
                1,
                false,
                false,
            )
        };
        let list = window_list(vec![window("é".repeat(200).as_str())]);
        assert_eq!(list["truncated"], false);
        let list = window_list(vec![window("é".repeat(201).as_str())]);
        assert_eq!(list["truncated"], true);
        assert_eq!(
            list["windows"][0]["title"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            200
        );
        let list = window_list(vec![window("a"); 65]);
        assert_eq!(list["truncated"], true);
        assert_eq!(list["windows"].as_array().unwrap().len(), 64);
        let list = window_list(vec![window(&"\u{1}".repeat(200)); 64]);
        assert_eq!(list["truncated"], true);
        assert!((50_000..64 * 1024).contains(&list.to_string().len()));
    }
}
