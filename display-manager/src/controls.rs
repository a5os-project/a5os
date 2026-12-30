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
    #[serde(default)]
    preferred: bool,
    #[serde(default)]
    refresh: f64,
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

// wlr-randr reports Hz as a floating point value, but matches modes in
// millihertz. Keep the current resolution, or the preferred one on an
// inactive head. Never construct a custom timing or trade pixels for Hz.
fn faster_mode(output: &Output) -> Option<String> {
    let current = output.modes.iter().find(|mode| mode.current);
    let base = current.or_else(|| output.modes.iter().find(|mode| mode.preferred))?;
    let rate = output
        .modes
        .iter()
        .filter(|mode| mode.width == base.width && mode.height == base.height)
        .map(|mode| mode.refresh)
        .max_by(f64::total_cmp)?;
    if rate <= current.map_or(0.0, |mode| mode.refresh) {
        return None;
    }
    Some(format!("{}x{}@{rate:.3}Hz", base.width, base.height))
}

// Change outputs and refresh rate in one compositor transaction. If a
// monitor rejects the faster mode, F6 must still be able to move the prompt.
fn arrange(outputs: &[Output], initial: bool, mut apply: impl FnMut(&[&str]) -> bool) -> bool {
    let Some(active) = outputs.iter().position(|o| o.enabled) else {
        return false;
    };
    let new = if initial {
        &outputs[active]
    } else if outputs.len() > 1 {
        &outputs[(active + 1) % outputs.len()]
    } else {
        return false;
    };
    let others = outputs.iter().filter(|o| o.enabled && o.name != new.name);
    let switching = !new.enabled || others.clone().next().is_some();
    let mut configure = |mode: Option<&str>| {
        let mut args = vec!["--output", &new.name];
        if let Some(mode) = mode {
            args.extend(["--mode", mode]);
        }
        if switching {
            args.extend(["--on", "--pos", "0,0"]);
            for other in others.clone() {
                args.extend(["--output", &other.name, "--off"]);
            }
        }
        apply(&args)
    };
    faster_mode(new).is_some_and(|mode| configure(Some(&mode))) || (switching && configure(None))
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
    if !result.status.success() {
        return "Display control unavailable.";
    }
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
    let initial = matches!(action, DisplayAction::Initial);
    if !initial && outputs.len() < 2 {
        return "No other display available.";
    }
    if arrange(&outputs, initial, |args| {
        Command::new("/usr/bin/wlr-randr")
            .args(args)
            .output()
            .is_ok_and(|r| r.status.success())
    }) {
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
        let switch = |args: &[&str]| {
            assert_eq!(
                args,
                [
                    "--output", "DP-1", "--on", "--pos", "0,0", "--output", "eDP-1", "--off"
                ]
            );
            true
        };
        assert!(arrange(&outputs, false, switch));
        assert!(!arrange(&outputs, true, |_| panic!()));
        outputs[0].enabled = true;
        assert!(arrange(&outputs, true, switch));
        assert!(arrange(&outputs, false, |args| args[1] == "eDP-1"));
        assert!(!arrange(&outputs[1..], false, |_| panic!()));
        assert!(!arrange(&outputs[..1], false, |_| panic!()));
    }

    #[test]
    fn single_display_uses_fastest_rate_at_current_resolution_once() {
        let mut outputs: Vec<Output> = serde_json::from_str(
            r#"[{"name":"DP-1","enabled":true,"modes":[
            {"width":2560,"height":1440,"refresh":59.95,"current":true},
            {"width":1920,"height":1080,"refresh":240,"preferred":true,"current":false},
            {"width":2560,"height":1440,"refresh":165.003006,"current":false},
            {"width":2560,"height":1440,"refresh":144,"current":false}
        ]}]"#,
        )
        .unwrap();
        assert!(arrange(&outputs, true, |args| {
            assert_eq!(args, ["--output", "DP-1", "--mode", "2560x1440@165.003Hz"]);
            true
        }));
        outputs[0].modes[0].current = false;
        outputs[0].modes[2].current = true;
        assert!(!arrange(&outputs, true, |_| panic!("already at maximum")));
    }

    #[test]
    fn cycle_uses_preferred_resolution_and_retries_without_rejected_rate() {
        let outputs: Vec<Output> = serde_json::from_str(
            r#"[
            {"name":"eDP-1","enabled":true},
            {"name":"DP-1","enabled":false,"modes":[
                {"width":3840,"height":2160,"refresh":60,"preferred":true,"current":false},
                {"width":3840,"height":2160,"refresh":120,"current":false},
                {"width":1920,"height":1080,"refresh":240,"current":false}
            ]}
        ]"#,
        )
        .unwrap();
        let mut attempts = 0;
        assert!(arrange(&outputs, false, |args| {
            attempts += 1;
            assert_eq!(&args[..2], ["--output", "DP-1"]);
            assert!(args.ends_with(&["--on", "--pos", "0,0", "--output", "eDP-1", "--off"]));
            if attempts == 1 {
                assert_eq!(&args[2..4], ["--mode", "3840x2160@120.000Hz"]);
                return false;
            }
            !args.contains(&"--mode")
        }));
        assert_eq!(attempts, 2);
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
        for action in [
            DisplayAction::Initial,
            DisplayAction::Cycle,
            DisplayAction::Scale,
        ] {
            assert!(display(true, action).starts_with("Preview only"));
        }
    }
}
