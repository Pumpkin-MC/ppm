// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

use std::fs;
use std::process::Command;

fn ppm() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ppm"));
    cmd.env("PPM_NO_SELF_INSTALL", "1")
        .env_remove("PPM_LOCALES_DIR")
        .env_remove("PPM_LOCALE")
        .env("PPM_LANG", "zh_CN")
        .env("LC_ALL", "C")
        .env_remove("PUMPKIN_MARKET_URL")
        .env_remove("PUMPKIN_PLUGINS_DIR")
        .env_remove("PPM_TOKEN")
        .env_remove("CLICOLOR_FORCE")
        .env("NO_COLOR", "1");
    cmd
}

fn run(cmd: &mut Command, code: i32) -> String {
    let output = cmd.output().expect("run ppm");
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    let (text, other) = if code == 0 {
        (output.stdout, output.stderr)
    } else {
        (output.stderr, output.stdout)
    };
    assert!(other.is_empty(), "unexpected output: {other:?}");
    String::from_utf8(text).expect("UTF-8 output")
}

#[test]
fn help_localizes_descriptions_headings_and_flags() {
    let help = run(ppm().arg("--help"), 0);
    for label in [
        "用法：ppm",
        "命令：",
        "选项：",
        "[别名：add, get]",
        "[环境变量：PPM_LOCALE",
        "[默认：https://market.pumpkinmc.org]",
        "打印本消息或给定子命令的帮助信息",
        "打印版本信息",
        "打印帮助信息（使用 '-h' 查看简要内容）",
    ] {
        assert!(help.contains(label), "missing {label} in {help}");
    }

    let short = run(ppm().arg("-h"), 0);
    assert!(short.contains("打印帮助信息（使用 '--help' 查看详细内容）"));
    let install = run(ppm().args(["help", "install"]), 0);
    assert!(install.contains("下载并安装插件"));
    assert!(install.contains("参数："));
    assert_eq!(install, run(ppm().args(["install", "--help"]), 0));

    for subcommand in ["install", "update"] {
        let help = run(
            ppm()
                .env("PPM_TOKEN", "private-value")
                .args([subcommand, "--help"]),
            0,
        );
        assert!(help.contains("PPM_TOKEN") && !help.contains("private-value"));
    }

    let update = run(ppm().args(["self-update", "--help"]), 0);
    assert!(update.contains("仅检查是否有新版本"));

    let version = run(ppm().arg("--version"), 0);
    assert_eq!(version.trim(), concat!("ppm ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn server_and_completions_use_localized_help_at_every_level() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("zh_CN.json"),
        r#"{
            "cli.cmd.server": "管理服务端",
            "cli.server.download": "下载服务端",
            "cli.server.versions": "查看服务端版本",
            "cli.server.download.version": "指定下载版本",
            "cli.server.versions.stable": "只列出稳定版",
            "cli.cmd.completions": "生成补全脚本",
            "cli.completions.shell": "指定目标终端"
        }"#,
    )
    .unwrap();
    let help = |args: &[&str]| run(ppm().env("PPM_LOCALES_DIR", dir.path()).args(args), 0);
    let root = help(&["--help"]);
    assert!(root.contains("管理服务端") && root.contains("生成补全脚本"));
    let server = help(&["server", "--help"]);
    assert!(server.contains("下载服务端") && server.contains("查看服务端版本"));
    for (subcommand, label) in [("download", "指定下载版本"), ("versions", "只列出稳定版")]
    {
        let nested = help(&["server", subcommand, "--help"]);
        assert_eq!(nested, help(&["help", "server", subcommand]));
        assert!(nested.contains(label), "{nested}");
        assert!(nested.contains("打印帮助信息（使用 '-h' 查看简要内容）"));
    }
    let completions = help(&["completions", "--help"]);
    assert!(completions.contains("指定目标终端") && completions.contains("[可选值："));
}

#[test]
fn completions_emit_only_the_shell_script() {
    let script = run(ppm().args(["completions", "zsh"]), 0);
    assert!(script.starts_with("#compdef ppm\n"));
    assert!(script.contains("ppm server download"));
    assert!(script.contains("仅显示稳定版"));
    assert!(script.contains("打印本消息或给定子命令的帮助信息"));
    assert!(!script.contains("Print this message or the help"));
    assert!(!script.contains('\0'));
}

#[test]
fn server_versions_localizes_pagination_errors() {
    let error = run(ppm().args(["server", "ls", "--limit", "0"]), 2);
    assert!(error.contains("--limit") && error.contains("请输入 1 到 4294967295 之间的整数"));
}

#[test]
fn server_rejects_musl_on_windows_before_downloading() {
    let error = run(
        ppm().args([
            "server", "download", "--os", "windows", "--arch", "x64", "--musl",
        ]),
        1,
    );
    assert!(
        error.contains("'--musl' 仅适用于 Linux 构建版本。"),
        "{error}"
    );
}

#[test]
fn locale_overrides_are_applied_before_help_is_rendered() {
    let english = run(ppm().env("PPM_LOCALE", "en_US").arg("--help"), 0);
    assert!(english.contains("Usage: ppm"));
    let chinese = run(
        ppm()
            .env("PPM_LOCALE", "en_US")
            .args(["--help", "--locale=zh-CN"]),
        0,
    );
    assert!(chinese.contains("用法：ppm"));
}

#[test]
fn parse_errors_keep_subcommand_usage_and_validation_cause() {
    let missing = run(ppm().arg("uninstall"), 2);
    assert!(missing.starts_with("错误：缺少以下必需参数"));
    assert!(missing.contains("<PLUGINS>..."));
    assert!(missing.contains(" uninstall "));
    assert!(missing.contains("更多信息请尝试"));

    let invalid = run(ppm().args(["search", "foo", "--limit", "abc"]), 2);
    assert!(invalid.contains("invalid digit"));
    assert!(!invalid.contains("用法："));
}

#[test]
fn suggestions_preserve_the_recovery_syntax() {
    let typo = run(ppm().arg("searc"), 2);
    assert!(typo.contains("无法识别的子命令 'searc'"));
    // Clap can also suggest `server` for this typo.
    assert!(
        typo.lines().any(|line| {
            line.trim_start().starts_with("提示：你是不是想输入 ") && line.contains("'search'")
        }),
        "{typo}"
    );
    let flag = run(ppm().arg("--local"), 2);
    assert!(flag.contains("提示：你是不是想输入 '--locale'"));
    let value = run(ppm().args(["search", "--bogus"]), 2);
    assert!(value.contains("发现未知参数 '--bogus'"));
    assert!(value.contains("请使用 '-- --bogus'"));
    let dash = run(ppm().args(["--", "search"]), 2);
    assert!(dash.contains("请移除其前面的 '--'"));
}

#[test]
fn error_styling_preserves_spacing_after_fullwidth_colons() {
    let plain = run(ppm().arg("--bogus"), 2);
    assert!(!plain.contains('\x1b'));
    assert!(plain.contains("用法：ppm"));
    let styled = run(
        ppm()
            .env_remove("NO_COLOR")
            .env("CLICOLOR_FORCE", "1")
            .arg("--bogus"),
        2,
    );
    assert!(styled.contains("用法：\x1b[0m\x1b[1mppm"), "{styled:?}");
}

#[test]
fn external_catalogs_extend_help_and_override_only_supplied_messages() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("qaa-qm.json"),
        r#"{"cli.long_about":"Gestionnaire {{ppm}}", "cli.arg.locale":"Langues : {locales}"}"#,
    )
    .unwrap();
    let mut command = ppm();
    command.env("PPM_LOCALES_DIR", dir.path()).arg("--help");
    let custom = run(command.env("PPM_LOCALE", "qaa_QM.UTF-8"), 0);
    assert!(custom.contains("Gestionnaire {ppm}"));
    assert!(custom.contains("Langues : ") && custom.contains("qaa_QM"));
    assert!(custom.contains("Usage: ppm"));

    fs::write(
        dir.path().join("zh-CN.json"),
        r#"{"cli.cmd.search":"自定义搜索"}"#,
    )
    .unwrap();
    let chinese = run(command.env("PPM_LOCALE", "zh-Hans"), 0);
    assert!(chinese.contains("自定义搜索"));
    assert!(chinese.contains("用法：ppm"));
    assert_eq!(chinese.matches("zh_CN").count(), 1);
}

#[test]
fn help_preserves_overrides_that_look_like_clap_labels() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("zh_CN.json"),
        r#"{
            "cli.long_about": "Print help for the subcommand(s)\nOptions:\nUsage: example",
            "cli.cmd.search": "Search [alias: example]",
            "cli.search.query": "Query [default: example]"
        }"#,
    )
    .unwrap();

    let help = |args: &[&str]| run(ppm().env("PPM_LOCALES_DIR", dir.path()).args(args), 0);
    let root = help(&["--help"]);
    assert!(root.starts_with("Print help for the subcommand(s)\nOptions:\nUsage: example"));
    assert!(root.contains("Search [alias: example] [别名：find]"));
    assert!(root.contains("用法：ppm"));
    assert!(help(&["search", "-h"]).contains("Query [default: example]"));
    assert!(help(&["help", "help"]).contains("打印子命令的帮助信息"));
}

#[test]
fn invalid_overrides_are_rejected_atomically_and_keep_json_clean() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("zh_CN.json");
    let mut command = ppm();
    command.env("PPM_LOCALES_DIR", dir.path()).arg("--help");
    for contents in [
        r#"{"cli.about":"override","cli.long_about":"override","install.failed":"missing argument"}"#,
        r#"{"cli.long_about":"override","cli.long_about":"duplicate"}"#,
        r#"{"cli.long_about":"override","clap.tip":"{broken"}"#,
        r#"{"cli.long_about":"override","unknown.key":"extra"}"#,
        r#"{"cli.long_about":"override","cli.about":1}"#,
        r#"{"cli.long_about":"override","clap.tip":" "}"#,
        r#"{"cli.long_about":"override""#,
    ] {
        fs::write(&path, contents).unwrap();
        let output = command.output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("ppm 是 Pumpkin"));
        assert!(String::from_utf8_lossy(&output.stderr).contains("zh_CN.json"));
    }

    let output = ppm()
        .env("PPM_LOCALES_DIR", dir.path())
        .args(["installed", "--json", "--plugins-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "[]");
    assert!(String::from_utf8_lossy(&output.stderr).contains("zh_CN.json"));
}

#[test]
fn install_preserves_an_existing_temporary_path_even_with_force() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("demo.tmp.download");
    fs::write(&existing, b"other plugin").unwrap();

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/demo.wasm", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        for line in BufReader::new(&stream).lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ntest")
            .unwrap();
    });

    let output = ppm()
        .args(["install", &url, "--force", "--plugins-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("demo.tmp.download"));
    server.join().unwrap();
    assert_eq!(fs::read(existing).unwrap(), b"other plugin");
    assert!(!dir.path().join("demo.wasm").exists());
}
