//! Guards over the source tree itself.

use std::fs;
use std::path::Path;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// v1 is read-only by construction: no HTTP verb other than GET appears in
/// the shipped code. Adding one must be a deliberate change to this test.
#[test]
fn no_write_http_calls_in_src() {
    let mut files = vec![];
    rust_files(Path::new("src"), &mut files);
    let forbidden = [
        ".post(",
        ".put(",
        ".patch(",
        ".delete(",
        "Method::POST",
        "Method::PUT",
        "Method::PATCH",
        "Method::DELETE",
        ".request(",
    ];
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "{} contains {needle}: abrevo v1 is read-only",
                f.display()
            );
        }
    }
}

/// A silenced test passes by not running, so the ignore attribute is banned here.
#[test]
fn no_ignored_tests() {
    let mut files = vec![];
    rust_files(Path::new("src"), &mut files);
    rust_files(Path::new("tests"), &mut files);
    let needle = ["#[", "ignore]"].concat();
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        assert!(
            !text.contains(&needle),
            "{} has an ignored test",
            f.display()
        );
    }
}
