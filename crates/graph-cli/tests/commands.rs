#[path = "../../graph-core/tests/support/mod.rs"]
mod support;
use serde_json::Value;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn executable_search_export_and_download_work_outside_the_source_directory() {
    let graph = support::start().await;
    let temp = tempfile::tempdir().unwrap();
    let exe = std::path::PathBuf::from(env!("CARGO_BIN_EXE_graph-cli"));
    let common = [
        "--access-token".to_owned(),
        "synthetic-cli-token".into(),
        "--graph-base-url".into(),
        format!("{}/v1.0", graph.mock.base),
    ];
    let export = temp.path().join("results.json");
    let output = tokio::process::Command::new(&exe)
        .args(&common)
        .args([
            "search",
            "--query",
            "invoice",
            "--request-rate",
            "100",
            "--export",
        ])
        .arg(&export)
        .current_dir(temp.path())
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&std::fs::read(export).unwrap()).unwrap();
    assert_eq!(result["items"].as_array().unwrap().len(), 4);
    assert_eq!(result["job"]["completion"], "exhausted");
    let output = tokio::process::Command::new(&exe)
        .args(&common)
        .args([
            "download",
            "--drive-id",
            "d",
            "--item-id",
            "a",
            "--request-rate",
            "100",
        ])
        .current_dir(temp.path())
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    let root = std::path::PathBuf::from(result["job"]["output_path"].as_str().unwrap());
    let expected = exe
        .parent()
        .unwrap()
        .join("downloads")
        .canonicalize()
        .unwrap();
    assert!(root.canonicalize().unwrap().starts_with(expected));
    assert_eq!(std::fs::read(root.join("Invoice.txt")).unwrap(), b"hello!");
    assert!(!temp.path().join("downloads").exists());
}
