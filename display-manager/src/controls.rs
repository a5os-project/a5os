// Fixed commands for the dedicated greeter. Preview never opens a system bus,
// starts an external process or talks to a real Wayland compositor.
use serde::Deserialize;
use std::process::Command;

#[derive(Clone, Copy, PartialEq)]
pub enum Power {
    Restart,
    Off,
}

impl Power {
    pub fn label(self) -> &'static str {
        match self {
            Self::Restart => "Restart",
            Self::Off => "Power off",
        }
    }

    pub fn execute(self, preview: bool) -> &'static str {
        if preview {
            return "Preview only. No power action was taken.";
        }
        let method = match self {
            Self::Restart => "Reboot",
            Self::Off => "PowerOff",
        };
        let result = Command::new("/usr/bin/busctl")
            .args([
                "--system",
                "--allow-interactive-authorization=no",
                "--timeout=8s",
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                method,
                "b",
                "false",
            ])
            .output();
        if result.is_ok_and(|r| r.status.success()) {
            "Request accepted."
        } else {
            "Unavailable. Sign in to manage power."
        }
    }
}

#[derive(Deserialize)]
struct Mode {
    width: u32,
    height: u32,
    current: bool,
}

#[derive(Deserialize, Default)]
struct Output {
    name: String,
    enabled: bool,
    #[serde(default)]
    scale: Option<f64>,
    #[serde(default)]
    modes: Vec<Mode>,
}

fn select(outputs: &[Output], initial: bool) -> Option<&str> {
    let i = outputs.iter().position(|o| o.enabled)?;
    if outputs.len() < 2 || (initial && outputs.iter().filter(|o| o.enabled).count() == 1) {
        return None;
    }
    let index = if initial { i } else { (i + 1) % outputs.len() };
    Some(&outputs[index].name)
}

#[derive(Clone, Copy)]
pub enum DisplayAction {
    Initial,
    Cycle,
    Scale,
}

fn scale(output: &Output) -> Option<&'static str> {
    let current = output.modes.iter().find(|mode| mode.current)?;
    if output.scale? > 1.0 {
        Some("1")
    } else if current.width >= 960 && current.height >= 960 {
        Some("2")
    } else {
        None
    }
}

pub fn display(preview: bool, action: DisplayAction) -> &'static str {
    if preview {
        return "Preview only. Display unchanged.";
    }
    let Ok(result) = Command::new("/usr/bin/wlr-randr").arg("--json").output() else {
        return "Display control unavailable.";
    };
    let Ok(outputs) = serde_json::from_slice::<Vec<Output>>(&result.stdout) else {
        return "Display control unavailable.";
    };
    if matches!(action, DisplayAction::Scale) {
        let Some(active) = outputs.iter().find(|output| output.enabled) else {
            return "No active display.";
        };
        let Some(scale) = scale(active) else {
            return "Use Large text at this resolution.";
        };
        return if Command::new("/usr/bin/wlr-randr")
            .args(["--output", &active.name, "--scale", scale])
            .output()
            .is_ok_and(|r| r.status.success())
        {
            "Scale changed. Press F7 to reset."
        } else {
            "Cannot scale this display."
        };
    }
    let Some(new) = select(&outputs, matches!(action, DisplayAction::Initial)) else {
        return "No other display available.";
    };
    // Keep the entire prompt on one monitor, even after hotplug.
    let mut command = Command::new("/usr/bin/wlr-randr");
    command.args(["--output", new, "--on", "--pos", "0,0"]);
    for other in outputs.iter().filter(|o| o.enabled && o.name != new) {
        command.args(["--output", &other.name, "--off"]);
    }
    if command.output().is_ok_and(|r| r.status.success()) {
        "Display switched. Press F6 to cycle."
    } else {
        "Cannot switch this display."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_active_output_and_wraparound() {
        let mut outputs = [
            Output {
                name: "DP-1".into(),
                enabled: false,
                ..Default::default()
            },
            Output {
                name: "eDP-1".into(),
                enabled: true,
                ..Default::default()
            },
        ];
        assert_eq!(select(&outputs, false), Some("DP-1"));
        assert!(select(&outputs, true).is_none());
        outputs[0].enabled = true;
        assert_eq!(select(&outputs, true), Some("DP-1"));
        assert_eq!(select(&outputs, false), Some("eDP-1"));
        assert!(select(&outputs[1..], false).is_none());
        assert!(select(&outputs[..1], false).is_none());
    }
    #[test]
    fn scaling_preserves_room_for_the_prompt_and_keyboard() {
        let mut output: Output = serde_json::from_str(
            r#"{"name":"eDP-1","enabled":true,"scale":1,
            "modes":[{"width":3840,"height":2160,"current":true}]}"#,
        )
        .unwrap();
        assert_eq!(scale(&output), Some("2"));
        output.modes[0].height = 800;
        assert_eq!(scale(&output), None);
        output.scale = Some(2.);
        assert_eq!(scale(&output), Some("1"));
    }
    #[test]
    fn preview_actions_never_execute() {
        for action in [Power::Restart, Power::Off] {
            assert!(action.execute(true).starts_with("Preview only"));
        }
        for action in [DisplayAction::Cycle, DisplayAction::Scale] {
            assert!(display(true, action).starts_with("Preview only"));
        }
    }
}
