//! The only program that checks permissions and runs desktop actions for
//! agents. D-Bus starts it on demand and it exits when idle.
mod bridge;
mod broker;
mod caller;
mod changes;
mod copies;
mod files;
mod grants;
mod process;
mod settings;
mod store;

use broker::Broker;
use gio::glib;
use std::process::ExitCode;

const NAME: &str = "org.a5os.Actions";
const PATH: &str = "/org/a5os/Actions";

fn main() -> ExitCode {
    let bus = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(bus) => bus,
        Err(error) => {
            eprintln!("No session bus: {error}");
            return ExitCode::FAILURE;
        }
    };
    // gio panics in its name callbacks once the connection is gone. This handler
    // comes before theirs. Files are written in one rename, so nothing is lost.
    bus.connect_closed(|_, _, _| std::process::exit(0));
    let main = glib::MainLoop::new(None, false);
    let broker = Broker::new(bus.clone(), main.clone());
    let node = gio::DBusNodeInfo::for_xml(include_str!("org.a5os.Actions.xml")).unwrap();
    let interface = node.lookup_interface(NAME).unwrap();
    let served = broker.clone();
    bus.register_object(PATH, &interface)
        .method_call(move |_, sender, _, _, method, args, reply| {
            let broker = served.clone();
            let sender = sender.unwrap_or_default().to_owned();
            let method = method.to_owned();
            glib::spawn_future_local(async move {
                let _active = broker.active();
                match broker.dispatch(&sender, &method, &args).await {
                    Ok(value) => reply.return_value(value.as_ref()),
                    Err(error) => reply.return_dbus_error(&error.code.dbus_name(), &error.message),
                }
            });
        })
        .build()
        .expect("the object path is free");
    let lost = main.clone();
    copies::tidy_later();
    broker.own(gio::bus_own_name_on_connection(
        &bus,
        NAME,
        gio::BusNameOwnerFlags::DO_NOT_QUEUE,
        |_, _| {},
        move |_, _| {
            eprintln!("Another broker is running.");
            lost.quit();
        },
    ));
    main.run();
    ExitCode::SUCCESS
}
