//! CLI smoke: export → keygen → sign with `--case` → offline verify → tamper → doctor.

use std::path::{Path, PathBuf};
use std::process::Command;

use os_int::model::AuditKind;
use os_int::paths::AppPaths;
use os_int::storage::Store;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_os-int"))
}

fn sandbox() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().expect("tempdir");
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    let paths = AppPaths::new(config.clone(), data.clone());
    paths.ensure_dirs().expect("dirs");
    (directory, config, data)
}

fn run(config: &Path, data: &Path, args: &[&str]) -> std::process::Output {
    bin()
        .args([
            "--config",
            config.to_str().expect("utf-8"),
            "--data-dir",
            data.to_str().expect("utf-8"),
        ])
        .args(args)
        .output()
        .expect("os-int")
}

fn run_offline(args: &[&str]) -> std::process::Output {
    bin().args(args).output().expect("os-int")
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn release_sign_verify_case_anchor_and_tamper_detection() {
    let (directory, config, data) = sandbox();
    {
        let paths = AppPaths::new(config.clone(), data.clone());
        let store = Store::open(&paths.database()).expect("store");
        store
            .create_investigation("Custody Case", "release signing")
            .expect("case");
    }

    let export_dir = directory.path().join("csv-export");
    let export = run(
        &config,
        &data,
        &[
            "export",
            "Custody Case",
            "--format",
            "csv",
            "--output",
            export_dir.to_str().expect("utf-8"),
        ],
    );
    assert!(
        export.status.success(),
        "export failed: {} {}",
        stdout(&export),
        stderr(&export)
    );
    assert!(export_dir.join("nodes.csv").exists());
    assert!(export_dir.join("edges.csv").exists());

    let key_path = directory.path().join("keys/analyst.key");
    let keygen = run(
        &config,
        &data,
        &[
            "release",
            "keygen",
            "--output",
            key_path.to_str().expect("utf-8"),
            "--label",
            "analyst",
            "--json",
        ],
    );
    assert!(
        keygen.status.success(),
        "keygen failed: {} {}",
        stdout(&keygen),
        stderr(&keygen)
    );
    let keygen_json: serde_json::Value =
        serde_json::from_slice(&keygen.stdout).expect("keygen json");
    let public_path = keygen_json["public_key_path"].as_str().expect("pub path");
    let fingerprint = keygen_json["key_fingerprint"].as_str().expect("fp");
    let private_raw = std::fs::read_to_string(&key_path).expect("private");
    let private_json: serde_json::Value = serde_json::from_str(&private_raw).expect("private json");
    let secret = private_json["secret_key_hex"].as_str().expect("secret");
    assert!(!stdout(&keygen).contains(secret));
    assert!(!stderr(&keygen).contains(secret));
    let pub_raw = std::fs::read_to_string(public_path).expect("pub");
    assert!(!pub_raw.contains(secret));
    assert!(!pub_raw.contains("secret_key"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&key_path)
            .expect("meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let sign = run(
        &config,
        &data,
        &[
            "release",
            "sign",
            export_dir.to_str().expect("utf-8"),
            "--key",
            key_path.to_str().expect("utf-8"),
            "--case",
            "Custody Case",
            "--max-marking",
            "tlp:green",
            "--json",
        ],
    );
    assert!(
        sign.status.success(),
        "sign failed: {} {}",
        stdout(&sign),
        stderr(&sign)
    );
    let sign_json: serde_json::Value = serde_json::from_slice(&sign.stdout).expect("sign json");
    let attestation_path = sign_json["attestation_path"].as_str().expect("attestation");
    assert_eq!(
        sign_json["key_fingerprint"].as_str().expect("fp"),
        fingerprint
    );
    assert!(sign_json["investigation_id"].as_str().is_some());

    let verify = run_offline(&[
        "release",
        "verify",
        export_dir.to_str().expect("utf-8"),
        "--attestation",
        attestation_path,
        "--public-key",
        public_path,
        "--json",
    ]);
    assert!(
        verify.status.success(),
        "verify failed: {} {}",
        stdout(&verify),
        stderr(&verify)
    );
    let verify_json: serde_json::Value =
        serde_json::from_slice(&verify.stdout).expect("verify json");
    assert_eq!(verify_json["valid"], true);

    let store =
        Store::open(&AppPaths::new(config.clone(), data.clone()).database()).expect("store");
    let investigation = store.require_investigation("Custody Case").expect("case");
    let audit = store.list_audit(investigation.id).expect("audit");
    let release = audit
        .iter()
        .find(|entry| entry.kind == AuditKind::ReleaseSigned)
        .expect("release_signed row");
    assert!(release.details.get("manifest_sha256").is_some());
    assert_eq!(release.details.get("key_fingerprint"), Some(fingerprint));
    assert!(!format!("{release:?}").contains(secret));
    let chain = store.verify_audit(investigation.id).expect("chain");
    assert!(chain.valid);

    let doctor = run(&config, &data, &["doctor"]);
    assert!(
        doctor.status.success(),
        "doctor failed: {} {}",
        stdout(&doctor),
        stderr(&doctor)
    );

    let sample = export_dir.join("nodes.csv");
    let mut bytes = std::fs::read(&sample).expect("read");
    if let Some(last) = bytes.last_mut() {
        *last ^= 0x01;
    } else {
        bytes.push(b'x');
    }
    std::fs::write(&sample, bytes).expect("tamper");
    let tampered = run_offline(&[
        "release",
        "verify",
        export_dir.to_str().expect("utf-8"),
        "--attestation",
        attestation_path,
        "--public-key",
        public_path,
    ]);
    assert!(
        !tampered.status.success(),
        "tampered verify should fail: {}",
        stdout(&tampered)
    );
}
