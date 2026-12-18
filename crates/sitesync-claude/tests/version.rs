//! `sitesync-claude --version` prints the workspace version, which a release
//! tags as `v<version>`.

use std::process::Command;

#[test]
fn version_flag_prints_the_workspace_version() {
    for flag in ["--version", "-V"] {
        let o = Command::new(env!("CARGO_BIN_EXE_sitesync-claude"))
            .arg(flag)
            .output()
            .expect("run sitesync-claude");
        assert!(o.status.success(), "{flag}: {o:?}");
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            concat!("sitesync-claude ", env!("CARGO_PKG_VERSION"), "\n"),
            "{flag}"
        );
    }
}
