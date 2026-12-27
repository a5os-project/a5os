//! Bounded, opt-in content search for files that are outside the desktop index.
use gtk::{gio, glib, prelude::*};
use std::{ffi::OsStr, fs::File, io::Read, path::Path, time::Duration};

const MAX_TEXT: u64 = 8 * 1024 * 1024;
const MAX_DOCUMENT: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Text,
    Office,
    Pdf,
}

fn format(mime: &str) -> Option<Format> {
    if mime == "application/pdf" {
        Some(Format::Pdf)
    } else if mime.starts_with("application/vnd.oasis.opendocument.")
        || mime.starts_with("application/vnd.openxmlformats-officedocument.")
    {
        Some(Format::Office)
    } else if mime.starts_with("text/") || gio::content_type_is_a(mime, "text/plain") {
        Some(Format::Text)
    } else {
        None
    }
}

fn open(path: &Path, limit: u64) -> Option<File> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(rustix::fs::open(path, flags, Mode::empty()).ok()?);
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.len() <= limit).then_some(file)
}

fn office_text(file: File) -> Option<String> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    if archive.len() > 4096 {
        return None;
    }
    let mut remaining = MAX_TEXT;
    let mut text = String::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).ok()?;
        let name = entry.name();
        if !matches!(
            name,
            "content.xml" | "word/document.xml" | "xl/sharedStrings.xml"
        ) && !(name.ends_with(".xml")
            && (name.starts_with("ppt/slides/slide") || name.starts_with("xl/worksheets/sheet")))
        {
            continue;
        }
        if entry.size() > remaining {
            return None;
        }
        let mut xml = String::new();
        entry.take(remaining + 1).read_to_string(&mut xml).ok()?;
        remaining = remaining.checked_sub(xml.len() as u64)?;
        let doc = roxmltree::Document::parse_with_options(
            &xml,
            roxmltree::ParsingOptions {
                nodes_limit: 150_000,
                ..Default::default()
            },
        )
        .ok()?;
        for node in doc.descendants().filter(|n| n.is_text()) {
            text.push_str(node.text()?);
            text.push(' ');
        }
    }
    Some(text)
}

// Dropping a tab or changing the query also ends the in-flight parser.
struct Parser(gio::Subprocess);
impl Drop for Parser {
    fn drop(&mut self) {
        if self.0.identifier().is_some() {
            self.0.force_exit();
        }
    }
}

async fn pdf_text(file: File) -> Option<String> {
    let launcher = gio::SubprocessLauncher::new(
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    );
    launcher.take_stdin_fd(Some(file.into()));
    let args = ["pdftotext", "-l", "100", "-enc", "UTF-8", "-", "-"].map(OsStr::new);
    let parser = Parser(launcher.spawn(&args).ok()?);
    let output = parser.0.stdout_pipe()?;
    let read = async {
        let mut data = Vec::new();
        loop {
            let bytes = output
                .read_bytes_future(64 * 1024, glib::Priority::LOW)
                .await
                .ok()?;
            if bytes.is_empty() {
                break;
            }
            if data.len() + bytes.len() > MAX_TEXT as usize {
                return None;
            }
            data.extend_from_slice(&bytes);
        }
        parser.0.wait_check_future().await.ok()?;
        String::from_utf8(data).ok()
    };
    glib::future_with_timeout(Duration::from_secs(4), read)
        .await
        .ok()?
}

pub(crate) async fn matches(file: &gio::File, info: &gio::FileInfo, terms: &[&str]) -> bool {
    if !file.has_uri_scheme("file")
        || info.is_symlink()
        || info.file_type() != gio::FileType::Regular
    {
        return false;
    }
    let Some(kind) = info.content_type().and_then(|mime| format(&mime)) else {
        return false;
    };
    let limit = if kind == Format::Text {
        MAX_TEXT
    } else {
        MAX_DOCUMENT
    };
    let Some(path) = file.path().filter(|_| info.size() as u64 <= limit) else {
        return false;
    };
    let Ok(Some(input)) = gio::spawn_blocking(move || open(&path, limit)).await else {
        return false;
    };
    let terms = terms.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    let check = move |text: String| {
        let lower = text.to_lowercase();
        terms.iter().all(|term| lower.contains(term))
    };
    if kind == Format::Pdf {
        let Some(text) = pdf_text(input).await else {
            return false;
        };
        return gio::spawn_blocking(move || check(text))
            .await
            .unwrap_or(false);
    }
    gio::spawn_blocking(move || {
        if kind == Format::Office {
            return office_text(input).is_some_and(check);
        }
        let mut bytes = vec![];
        input.take(MAX_TEXT).read_to_end(&mut bytes).is_ok()
            && check(String::from_utf8_lossy(&bytes).into_owned())
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Seek, Write},
        os::unix::fs::symlink,
    };

    #[test]
    fn office_search_reads_body_but_skips_properties_and_markup() {
        let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
        for (name, data) in [
            ("docProps/core.xml", "<author>private</author>"),
            ("word/document.xml", "<doc><p>Harbor &amp; Sea</p></doc>"),
            ("ppt/slides/slide1.xml", "<slide>Fjord</slide>"),
            ("xl/sharedStrings.xml", "<cell>Waves</cell>"),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        let mut file = zip.finish().unwrap();
        file.rewind().unwrap();
        assert_eq!(office_text(file).unwrap(), "Harbor & Sea Fjord Waves ");
    }

    #[test]
    fn content_scan_rechecks_type_and_size_when_opening() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("note");
        let link = dir.path().join("link");
        std::fs::write(&data, b"example").unwrap();
        symlink(&data, &link).unwrap();
        assert!(open(&data, 7).is_some());
        assert!(open(&data, 6).is_none());
        assert!(open(&link, 7).is_none());
        assert!(open(dir.path(), 7).is_none());
    }
}
