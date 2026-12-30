//! Resolve active device links on demand. No persistent monitor, process
//! inspection, window titles, device serials or raw graph data in Shell.
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

fn names(graph: &[Value], video: bool) -> BTreeSet<String> {
    let nodes: BTreeMap<_, _> = graph
        .iter()
        .filter_map(|obj| Some((obj["id"].as_u64()?, &obj["info"])))
        .collect();
    let (source, stream) = if video {
        ("Video/Source", "Stream/Input/Video")
    } else {
        ("Audio/Source", "Stream/Input/Audio")
    };
    graph
        .iter()
        .filter_map(|link| {
            let info = &link["info"];
            if info["state"] != "active" {
                return None;
            }
            let src = &nodes.get(&info["output-node-id"].as_u64()?)?["props"];
            let dest = &nodes.get(&info["input-node-id"].as_u64()?)?["props"];
            let virtual_mic = !video && src["media.class"] == "Audio/Source/Virtual";
            if (src["media.class"] != source && !virtual_mic) || dest["media.class"] != stream {
                return None;
            }
            // Screen-sharing streams can also be Video/Source nodes.
            if video
                && src["media.role"] != "Camera"
                && !matches!(src["device.api"].as_str(), Some("v4l2" | "libcamera"))
                && !matches!(
                    src["factory.name"].as_str(),
                    Some("api.v4l2.source" | "api.libcamera.source")
                )
            {
                return None;
            }
            let client = dest["client.id"].as_u64().and_then(|id| nodes.get(&id));
            let name = dest["application.name"]
                .as_str()
                .or_else(|| client?["props"]["application.name"].as_str())
                .or_else(|| dest["application.id"].as_str())
                .unwrap_or("Unknown application");
            let text: String = name.chars().filter(|c| !c.is_control()).take(72).collect();
            Some(if text.trim().is_empty() {
                "Unknown application".into()
            } else {
                text
            })
        })
        .collect()
}

pub fn report(video: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut child = Command::new("/usr/bin/pw-dump")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.take(4 * 1024 * 1024).read_to_end(&mut bytes);
        let _ = tx.send(bytes);
    });
    let bytes = rx.recv_timeout(Duration::from_secs(2));
    let _ = child.kill();
    child.wait()?;
    let graph: Vec<Value> = serde_json::from_slice(&bytes?)?;
    println!("{}", serde_json::to_string(&names(&graph, video))?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_active_links_to_the_requested_device() {
        let mut graph = vec![
            json!({"id": 8, "info":{"props":{"media.class":"Video/Source","media.role":"Camera"}}}),
            json!({"id": 9, "info":{"props":{"media.class":"Stream/Input/Video","client.id":7}}}),
            json!({"id": 7, "info":{"props":{"application.name":"Calls"}}}),
            json!({"info":{"state":"active","input-node-id":9,"output-node-id":8}}),
        ];
        graph.push(graph[3].clone());
        assert_eq!(names(&graph, true), BTreeSet::from(["Calls".into()]));
        assert!(names(&graph, false).is_empty());
        graph[0]["info"]["props"]["media.role"] = json!("Screen");
        assert!(names(&graph, true).is_empty());
        graph[0]["info"]["props"]["media.class"] = json!("Audio/Source");
        graph[1]["info"]["props"]["media.class"] = json!("Stream/Input/Audio");
        assert_eq!(names(&graph, false), BTreeSet::from(["Calls".into()]));
        graph[0]["info"]["props"]["media.class"] = json!("Audio/Source/Virtual");
        assert_eq!(names(&graph, false), BTreeSet::from(["Calls".into()]));
        graph[3]["info"]["state"] = json!("paused");
        graph.pop();
        assert!(names(&graph, false).is_empty());
    }
}
