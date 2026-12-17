use std::{
    collections::BTreeSet,
    env,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

const EXPECTED_SUMMARY_VERSION: &str = "0.12.0"; // x-release-please-version

#[test]
fn cli_reports_release_version() {
    let output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .arg("--version")
        .output()
        .expect("failed to run codescythe CLI");

    assert!(output.status.success(), "{}", output_text(&output));
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "codescythe 0.12.0" // x-release-please-version
    );
}

#[test]
fn cli_resolves_oxc_resolution_fixture() {
    let output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .args([
            "-C",
            path_arg(&runfile("tests/fixtures/oxc-resolution")),
            "--json",
        ])
        .output()
        .expect("failed to run codescythe CLI");

    assert_eq!(output.status.code(), Some(1), "{}", output_text(&output));
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let analysis: Value =
        serde_json::from_slice(&output.stdout).expect("CLI stdout should be JSON");
    assert_eq!(analysis["counters"]["unresolved"], 0);

    let files = analysis["issues"]["files"]
        .as_object()
        .expect("files should be an object");
    assert!(files.contains_key("app/dead.ts"));
    assert!(!files.contains_key("app/aliased.ts"));
    assert!(!files.contains_key("app/internal.ts"));
    assert!(!files.contains_key("app/extension.ts"));

    let exports = analysis["issues"]["exports"]
        .as_object()
        .expect("exports should be an object");
    assert!(exports["app/aliased.ts"]
        .as_object()
        .expect("app/aliased.ts exports should be an object")
        .contains_key("unusedAliased"));
    assert!(exports["app/internal.ts"]
        .as_object()
        .expect("app/internal.ts exports should be an object")
        .contains_key("unusedInternal"));
    assert!(exports["app/extension.ts"]
        .as_object()
        .expect("app/extension.ts exports should be an object")
        .contains_key("unusedExtension"));
}

#[test]
fn cli_enforces_expected_unused_files() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after UNIX_EPOCH")
        .as_nanos();
    let fixture = env::temp_dir().join(format!(
        "codescythe-e2e-expect-error-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(fixture.join("src")).unwrap();
    fs::write(
        fixture.join("codescythe.json"),
        r#"{"entry":"src/main.ts","project":"src/**/*.ts"}"#,
    )
    .unwrap();
    fs::write(fixture.join("src/main.ts"), "console.log('entry');\n").unwrap();
    fs::write(
        fixture.join("src/detached.ts"),
        "// codescythe-expect-error unused-file -- loaded by framework\nexport const detached = 1;\n",
    )
    .unwrap();

    let cli = runfile("crates/codescythe_cli/codescythe");
    let suppressed = Command::new(&cli)
        .args(["-C", path_arg(&fixture), "--json"])
        .output()
        .expect("failed to run codescythe CLI");
    assert!(suppressed.status.success(), "{}", output_text(&suppressed));
    let analysis: Value =
        serde_json::from_slice(&suppressed.stdout).expect("CLI stdout should be JSON");
    assert!(analysis["issues"]["files"].as_object().unwrap().is_empty());

    fs::write(
        fixture.join("src/main.ts"),
        "import { detached } from './detached';\nconsole.log(detached);\n",
    )
    .unwrap();
    let stale = Command::new(&cli)
        .args(["-C", path_arg(&fixture)])
        .output()
        .expect("failed to run codescythe CLI");
    assert_eq!(stale.status.code(), Some(2), "{}", output_text(&stale));
    let stderr = String::from_utf8_lossy(&stale.stderr);
    assert!(stderr.contains("unused-file expectation failed"), "{stderr}");
    assert!(stderr.contains("src/detached.ts"), "{stderr}");

    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn cli_profile_writes_to_stderr_without_polluting_json() {
    let output = Command::new(runfile("crates/codescythe_cli/codescythe_profiling"))
        .env("CODESCYTHE_PROFILE", "1")
        .args([
            "-C",
            path_arg(&runfile("tests/fixtures/oxc-resolution")),
            "--json",
        ])
        .output()
        .expect("failed to run codescythe CLI");

    assert_eq!(output.status.code(), Some(1), "{}", output_text(&output));
    let analysis: Value =
        serde_json::from_slice(&output.stdout).expect("CLI stdout should remain JSON");
    assert_eq!(analysis["counters"]["unresolved"], 0);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("codescythe profile:"), "{stderr}");
    assert!(stderr.contains("codescythe cli profile:"), "{stderr}");
    assert!(stderr.contains("json serialization"), "{stderr}");
}

#[test]
fn cli_default_build_ignores_profile_env() {
    let output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .env("CODESCYTHE_PROFILE", "1")
        .args([
            "-C",
            path_arg(&runfile("tests/fixtures/oxc-resolution")),
            "--json",
        ])
        .output()
        .expect("failed to run codescythe CLI");

    assert_eq!(output.status.code(), Some(1), "{}", output_text(&output));
    serde_json::from_slice::<Value>(&output.stdout).expect("CLI stdout should remain JSON");
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr from default build: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn cli_tracks_tests_as_leaf_files_and_fixes_removed_code_tests() {
    let cli = runfile("crates/codescythe_cli/codescythe");
    let fixture = runfile("tests/fixtures/test-file-usage");

    let output = Command::new(&cli)
        .args(["-C", path_arg(&fixture), "--json"])
        .output()
        .expect("failed to run codescythe CLI");

    assert_eq!(output.status.code(), Some(1), "{}", output_text(&output));
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let analysis: Value =
        serde_json::from_slice(&output.stdout).expect("CLI stdout should be JSON");
    assert_json_snapshot(
        "test-file-usage analysis",
        &output.stdout,
        &runfile("tests/fixtures/test-file-usage/analysis.snapshot.json"),
    );

    let files = object_keys(&analysis["issues"]["files"]);
    assert!(files.contains("src/dead.ts"));
    assert!(files.contains("src/dead.test.ts"));
    assert!(files.contains("src/dead-wrapper.test.ts"));
    assert!(files.contains("src/namespace.test.ts"));
    assert!(files.contains("src/types.test.ts"));
    assert!(!files.contains("src/live.ts"));
    assert!(!files.contains("src/live.test.ts"));
    assert!(!files.contains("src/module.ts"));
    assert!(!files.contains("src/module.spec.ts"));
    assert!(!files.contains("src/namespace.ts"));
    assert!(!files.contains("src/types.ts"));

    let exports = analysis["issues"]["exports"]
        .as_object()
        .expect("exports should be an object");
    assert!(!exports.contains_key("src/module.ts"));
    assert!(exports["src/namespace.ts"]
        .as_object()
        .expect("src/namespace.ts exports should be an object")
        .contains_key("onlyForNamespaceTest"));
    assert!(exports["src/types.ts"]
        .as_object()
        .expect("src/types.ts exports should be an object")
        .contains_key("OnlyForTypeTest"));

    let writable_fixture = copy_fixture_to_temp(&fixture, "test-file-usage");
    let fix_output = Command::new(&cli)
        .args(["-C", path_arg(&writable_fixture), "--fix", "--json"])
        .output()
        .expect("failed to run codescythe CLI with --fix");

    assert_eq!(
        fix_output.status.code(),
        Some(1),
        "{}",
        output_text(&fix_output)
    );
    assert!(
        fix_output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&fix_output.stderr)
    );

    let fix_result: Value =
        serde_json::from_slice(&fix_output.stdout).expect("fix stdout should be JSON");
    assert_json_snapshot(
        "test-file-usage fix",
        &fix_output.stdout,
        &runfile("tests/fixtures/test-file-usage/fix.snapshot.json"),
    );

    assert_eq!(
        string_set(&fix_result["removedFiles"]),
        BTreeSet::from([
            "src/dead-wrapper.test.ts".to_string(),
            "src/dead.test.ts".to_string(),
            "src/dead.ts".to_string(),
            "src/namespace.test.ts".to_string(),
            "src/types.test.ts".to_string(),
        ])
    );
    assert_eq!(
        string_set(&fix_result["changedFiles"]),
        BTreeSet::from([
            "src/namespace.ts".to_string(),
            "src/types.ts".to_string(),
        ])
    );
    assert_eq!(fix_result["removedExports"], 2);

    assert!(!writable_fixture.join("src/dead.ts").exists());
    assert!(!writable_fixture.join("src/dead.test.ts").exists());
    assert!(!writable_fixture.join("src/dead-wrapper.test.ts").exists());
    assert!(writable_fixture.join("src/module.spec.ts").exists());
    assert!(!writable_fixture.join("src/namespace.test.ts").exists());
    assert!(!writable_fixture.join("src/types.test.ts").exists());
    assert!(writable_fixture.join("src/live.test.ts").exists());
    assert_eq!(
        fs::read_to_string(writable_fixture.join("src/module.ts")).unwrap(),
        "export const used = 1;\nexport const onlyForTest = 2;\n"
    );
    assert_eq!(
        fs::read_to_string(writable_fixture.join("src/namespace.ts")).unwrap(),
        "export const usedNamespace = 1;\n"
    );
    assert_eq!(
        fs::read_to_string(writable_fixture.join("src/types.ts")).unwrap(),
        "export type UsedType = { value: number };\n"
    );

    fs::remove_dir_all(&writable_fixture).unwrap();
}

#[test]
fn cli_queries_dependency_paths() {
    let output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&runfile("tests/fixtures/test-file-usage")),
            "--json",
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query");

    assert!(output.status.success(), "{}", output_text(&output));
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let query: Value = serde_json::from_slice(&output.stdout).expect("query stdout should be JSON");
    assert_eq!(query["kind"], "somepath");
    assert_eq!(query["paths"][0]["nodes"][0]["path"], "src/main.ts");
    assert_eq!(query["paths"][0]["nodes"][1]["path"], "src/module.ts");
    assert_eq!(query["paths"][0]["nodes"][1]["symbol"], "used");
    assert_eq!(query["paths"][0]["edges"][0]["kind"], "namedImport");
    assert_eq!(query["diagnostics"]["sourceMatchCount"], 1);
    assert_eq!(query["diagnostics"]["targetMatchCount"], 1);
    assert_eq!(query["diagnostics"]["pathNodeCount"], 2);
    assert_eq!(query["diagnostics"]["pathEdgeCount"], 1);

    let text_output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&runfile("tests/fixtures/test-file-usage")),
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query with text output");

    assert!(text_output.status.success(), "{}", output_text(&text_output));
    let text = String::from_utf8_lossy(&text_output.stdout);
    assert!(
        text.contains("From selector: src/main.ts (file selector, 1 matched node)"),
        "{text}"
    );
    assert!(
        text.contains("To selector: src/module.ts:used (export selector, 1 matched node)"),
        "{text}"
    );
    assert!(
        text.contains("Summary: pathNodes=2, pathEdges=1"),
        "{text}"
    );

    let mermaid_output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&runfile("tests/fixtures/test-file-usage")),
            "--output",
            "mermaid",
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query with mermaid output");

    assert!(
        mermaid_output.status.success(),
        "{}",
        output_text(&mermaid_output)
    );
    let mermaid = String::from_utf8_lossy(&mermaid_output.stdout);
    assert!(mermaid.contains("flowchart LR"), "{mermaid}");
    assert!(mermaid.contains("src/module.ts:used"), "{mermaid}");
    assert!(mermaid.contains("named import ./module:used"), "{mermaid}");

    let svg_output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&runfile("tests/fixtures/test-file-usage")),
            "--output",
            "svg",
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query with svg output");

    assert!(svg_output.status.success(), "{}", output_text(&svg_output));
    let svg = String::from_utf8_lossy(&svg_output.stdout);
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("src/module.ts:used"), "{svg}");

    let no_path_output = Command::new(runfile("crates/codescythe_cli/codescythe"))
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&runfile("tests/fixtures/test-file-usage")),
            "src/main.ts",
            "src/dead.ts",
        ])
        .output()
        .expect("failed to run codescythe query with no matching path");

    assert!(
        no_path_output.status.success(),
        "{}",
        output_text(&no_path_output)
    );
    let no_path = String::from_utf8_lossy(&no_path_output.stdout);
    assert!(
        no_path.contains("No path found from src/main.ts to src/dead.ts"),
        "{no_path}"
    );
    assert!(
        no_path.contains("From selector: src/main.ts (file selector, 1 matched node)"),
        "{no_path}"
    );
    assert!(
        no_path.contains("To selector: src/dead.ts (file selector, 1 matched node)"),
        "{no_path}"
    );
    assert!(
        no_path.contains("Summary: pathNodes=0, pathEdges=0"),
        "{no_path}"
    );
}

#[test]
fn cli_prints_runtime_static_dynamic_import_conflicts() {
    let fixture = env::temp_dir().join(format!(
        "codescythe-e2e-import-conflicts-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after UNIX_EPOCH")
            .as_nanos()
    ));
    fs::create_dir_all(fixture.join("src")).unwrap();
    fs::write(
        fixture.join("codescythe.json"),
        r#"{
          "entry": "src/main.ts",
          "project": "src/**/*.ts"
        }"#,
    )
    .unwrap();
    fs::write(
        fixture.join("src/main.ts"),
        "import { value } from './module';\nvoid import('./module');\nconsole.log(value);\n",
    )
    .unwrap();
    fs::write(
        fixture.join("src/module.ts"),
        "export const value = 1;\n",
    )
    .unwrap();

    let cli = runfile("crates/codescythe_cli/codescythe");
    let output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
        ])
        .output()
        .expect("failed to run import conflict query");

    assert_eq!(output.status.code(), Some(1), "{}", output_text(&output));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("Found 1 module with runtime static/dynamic import conflicts:"),
        "{text}"
    );
    assert!(text.contains("src/module.ts"), "{text}");
    assert!(
        text.contains("src/main.ts -- named import ./module"),
        "{text}"
    );
    assert!(
        text.contains("src/main.ts -- dynamic import ./module"),
        "{text}"
    );
    assert!(
        text.contains("shortest conflicting entrypoint route (src/main.ts):"),
        "{text}"
    );
    assert!(text.contains("runtime static path:"), "{text}");
    assert!(text.contains("dynamic path:"), "{text}");

    let json_output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
            "--json",
        ])
        .output()
        .expect("failed to run JSON import conflict query");

    assert_eq!(
        json_output.status.code(),
        Some(1),
        "{}",
        output_text(&json_output)
    );
    let json: Value =
        serde_json::from_slice(&json_output.stdout).expect("conflicts stdout should be JSON");
    assert_eq!(json["scannedFileCount"], 2);
    assert_eq!(json["entrypointCount"], 1);
    assert_eq!(json["suppressedConflictCount"], 0);
    assert_eq!(json["conflicts"][0]["target"], "src/module.ts");
    assert_eq!(
        json["conflicts"][0]["runtimeStaticImports"][0]["kind"],
        "namedImport"
    );
    assert_eq!(
        json["conflicts"][0]["dynamicImports"][0]["kind"],
        "dynamicImport"
    );
    assert_eq!(
        json["conflicts"][0]["entrypointRoute"]["entrypoint"],
        "src/main.ts"
    );
    assert_eq!(
        json["conflicts"][0]["entrypointRoute"]["runtimeStaticPath"]["nodes"][0]["path"],
        "src/main.ts"
    );
    assert_eq!(
        json["conflicts"][0]["entrypointRoute"]["dynamicPath"]["edges"][0]["kind"],
        "dynamicImport"
    );

    fs::write(
        fixture.join("src/main.ts"),
        "// codescythe-ignore-next-line import-conflict -- dedicated entrypoint preload\n\
         import { value } from './module';\n\
         void import('./module');\n\
         console.log(value);\n",
    )
    .unwrap();
    let suppressed_output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
        ])
        .output()
        .expect("failed to run suppressed import conflict query");
    assert_eq!(
        suppressed_output.status.code(),
        Some(0),
        "{}",
        output_text(&suppressed_output)
    );
    let suppressed_text = String::from_utf8_lossy(&suppressed_output.stdout);
    assert!(
        suppressed_text.contains("Suppressed intentional import conflicts for 1 module"),
        "{suppressed_text}"
    );

    let suppressed_json_output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
            "--json",
        ])
        .output()
        .expect("failed to run suppressed JSON import conflict query");
    assert_eq!(
        suppressed_json_output.status.code(),
        Some(0),
        "{}",
        output_text(&suppressed_json_output)
    );
    let suppressed_json: Value = serde_json::from_slice(&suppressed_json_output.stdout)
        .expect("suppressed conflicts stdout should be JSON");
    assert_eq!(suppressed_json["suppressedConflictCount"], 1);
    assert_eq!(suppressed_json["conflicts"], serde_json::json!([]));

    fs::write(
        fixture.join("src/main.ts"),
        "// codescythe-ignore-next-line import-conflict-preload -- dedicated route preload\n\
         import { value } from './module';\n\
         void import('./child');\n\
         console.log(value);\n",
    )
    .unwrap();
    fs::write(
        fixture.join("src/module.ts"),
        "import { child } from './child';\nexport const value = child;\n",
    )
    .unwrap();
    fs::write(
        fixture.join("src/child.ts"),
        "export const child = 1;\n",
    )
    .unwrap();
    let preload_json_output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
            "--json",
        ])
        .output()
        .expect("failed to run preload-suppressed JSON import conflict query");
    assert_eq!(
        preload_json_output.status.code(),
        Some(0),
        "{}",
        output_text(&preload_json_output)
    );
    let preload_json: Value = serde_json::from_slice(&preload_json_output.stdout)
        .expect("preload-suppressed conflicts stdout should be JSON");
    assert_eq!(preload_json["suppressedConflictCount"], 1);
    assert_eq!(preload_json["conflicts"], serde_json::json!([]));

    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn cli_import_conflicts_prints_all_entrypoint_paths() {
    let fixture = env::temp_dir().join(format!(
        "codescythe-e2e-import-conflict-entrypoints-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after UNIX_EPOCH")
            .as_nanos()
    ));
    fs::create_dir_all(fixture.join("src")).unwrap();
    fs::write(
        fixture.join("codescythe.json"),
        r#"{
          "entry": ["src/a.ts", "src/b.ts"],
          "project": "src/**/*.ts"
        }"#,
    )
    .unwrap();
    for entrypoint in ["a", "b"] {
        fs::write(
            fixture.join(format!("src/{entrypoint}.ts")),
            "import { value } from './module';\nvoid import('./module');\nconsole.log(value);\n",
        )
        .unwrap();
    }
    fs::write(
        fixture.join("src/module.ts"),
        "export const value = 1;\n",
    )
    .unwrap();

    let cli = runfile("crates/codescythe_cli/codescythe");
    let output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
            "--all-paths",
        ])
        .output()
        .expect("failed to run all-paths import conflict query");

    assert_eq!(output.status.code(), Some(1), "{}", output_text(&output));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("conflicting entrypoints (2; 1 alternate route):"),
        "{text}"
    );
    assert!(
        text.contains("conflicting entrypoint routes:\n    src/a.ts:"),
        "{text}"
    );
    assert!(text.contains("\n    src/b.ts:"), "{text}");

    let json_output = Command::new(&cli)
        .args([
            "query",
            "import-conflicts",
            "-C",
            path_arg(&fixture),
            "--json",
        ])
        .output()
        .expect("failed to run JSON import conflict query");
    let json: Value =
        serde_json::from_slice(&json_output.stdout).expect("conflicts stdout should be JSON");
    assert_eq!(
        json["conflicts"][0]["entrypoints"],
        serde_json::json!(["src/a.ts", "src/b.ts"])
    );
    assert_eq!(
        json["conflicts"][0]["alternateEntrypointRouteCount"],
        1
    );
    assert_eq!(
        json["conflicts"][0]["alternateEntrypointRoutes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn cli_query_includes_unresolved_imports_when_requested() {
    let cli = runfile("crates/codescythe_cli/codescythe");
    let fixture = env::temp_dir().join(format!(
        "codescythe-e2e-query-omit-unresolved-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after UNIX_EPOCH")
            .as_nanos()
    ));
    fs::create_dir_all(fixture.join("src")).unwrap();
    fs::write(
        fixture.join("src/main.ts"),
        "import { used } from './module';\nimport { missing } from '#generated/missing';\nconsole.log(used, missing);\n",
    )
    .unwrap();
    fs::write(fixture.join("src/module.ts"), "export const used = 1;\n").unwrap();
    fs::write(
        fixture.join("src/unrelated.ts"),
        "import { unrelated } from '#generated/unrelated';\nconsole.log(unrelated);\n",
    )
    .unwrap();

    let default_output = Command::new(&cli)
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&fixture),
            "--json",
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query");

    assert!(
        default_output.status.success(),
        "{}",
        output_text(&default_output)
    );
    let default_query: Value =
        serde_json::from_slice(&default_output.stdout).expect("query stdout should be JSON");
    assert!(default_query.get("unresolved").is_none(), "{default_query}");
    assert_eq!(default_query["paths"][0]["nodes"][0]["path"], "src/main.ts");
    assert_eq!(default_query["paths"][0]["nodes"][1]["path"], "src/module.ts");

    let included_output = Command::new(&cli)
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&fixture),
            "--json",
            "--include-unresolved",
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query");

    assert!(
        included_output.status.success(),
        "{}",
        output_text(&included_output)
    );
    let included_query: Value =
        serde_json::from_slice(&included_output.stdout).expect("query stdout should be JSON");
    assert_eq!(
        included_query["unresolved"][0]["specifier"],
        "#generated/missing"
    );
    assert_eq!(
        included_query["unresolved"][1]["specifier"],
        "#generated/unrelated"
    );

    let related_output = Command::new(&cli)
        .args([
            "query",
            "somepath",
            "-C",
            path_arg(&fixture),
            "--json",
            "--include-unresolved=related",
            "src/main.ts",
            "src/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query with related unresolved imports");

    assert!(
        related_output.status.success(),
        "{}",
        output_text(&related_output)
    );
    let related_query: Value =
        serde_json::from_slice(&related_output.stdout).expect("query stdout should be JSON");
    assert_eq!(
        related_query["unresolved"][0]["specifier"],
        "#generated/missing"
    );
    assert_eq!(
        related_query["unresolved"]
            .as_array()
            .expect("unresolved should be an array")
            .len(),
        1
    );

    fs::remove_dir_all(&fixture).unwrap();
}

#[cfg(unix)]
#[test]
fn cli_query_honors_global_directory_and_config_flags() {
    let cli = runfile("crates/codescythe_cli/codescythe");
    let fixture = env::temp_dir().join(format!(
        "codescythe-e2e-query-global-flags-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after UNIX_EPOCH")
            .as_nanos()
    ));
    fs::create_dir_all(fixture.join("app")).unwrap();
    fs::create_dir_all(fixture.join(".agents/plugins")).unwrap();
    fs::write(
        fixture.join("custom-codescythe.json"),
        r#"{
          "project": "app/**/*.ts",
          "ignore": [".agents", ".agents/**"]
        }"#,
    )
    .unwrap();
    fs::write(
        fixture.join("app/main.ts"),
        "import { used } from './module';\nconsole.log(used);\n",
    )
    .unwrap();
    fs::write(fixture.join("app/module.ts"), "export const used = 1;\n").unwrap();
    std::os::unix::fs::symlink(
        fixture.join("missing-symlink-target"),
        fixture.join(".agents/plugins/broken"),
    )
    .unwrap();

    let output = Command::new(&cli)
        .args([
            "-C",
            path_arg(&fixture),
            "-c",
            path_arg(&fixture.join("custom-codescythe.json")),
            "query",
            "somepath",
            "--json",
            "app/main.ts",
            "app/module.ts:used",
        ])
        .output()
        .expect("failed to run codescythe query");

    assert!(output.status.success(), "{}", output_text(&output));
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let query: Value = serde_json::from_slice(&output.stdout).expect("query stdout should be JSON");
    assert_eq!(query["kind"], "somepath");
    assert_eq!(query["paths"][0]["nodes"][0]["path"], "app/main.ts");
    assert_eq!(query["paths"][0]["nodes"][1]["path"], "app/module.ts");

    fs::remove_dir_all(&fixture).unwrap();
}

#[test]
fn cli_explains_exports_and_doctors_config() {
    let cli = runfile("crates/codescythe_cli/codescythe");
    let fixture = env::temp_dir().join(format!(
        "codescythe-e2e-explain-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after UNIX_EPOCH")
            .as_nanos()
    ));
    fs::create_dir_all(fixture.join("src")).unwrap();
    fs::write(
        fixture.join("codescythe.json"),
        r##"{
          "entry": "src/main.ts",
          "project": "src/**/*.ts",
          "unresolvedImports": {
            "ignore": ["#workspace/frontend/**"]
          }
        }"##,
    )
    .unwrap();
    fs::write(
        fixture.join("package.json"),
        r##"{
          "imports": {
            "#workspace/*": "./workspace/*.ts"
          }
        }"##,
    )
    .unwrap();
    fs::write(
        fixture.join("src/main.ts"),
        "import { used } from './module';\nconsole.log(used);\n",
    )
    .unwrap();
    fs::write(
        fixture.join("src/module.ts"),
        "export const used = 1;\nexport const dead = 2;\n",
    )
    .unwrap();

    let explain_output = Command::new(&cli)
        .args([
            "-C",
            path_arg(&fixture),
            "--json",
            "--explain-export",
            "src/module.ts:dead",
        ])
        .output()
        .expect("failed to run codescythe explain");
    assert_eq!(
        explain_output.status.code(),
        Some(1),
        "{}",
        output_text(&explain_output)
    );
    let analysis: Value =
        serde_json::from_slice(&explain_output.stdout).expect("explain stdout should be JSON");
    assert_eq!(analysis["explainExport"]["status"], "dead");
    assert_eq!(analysis["summary"]["version"], EXPECTED_SUMMARY_VERSION);
    assert_eq!(analysis["summary"]["projectCount"], 2);
    assert_eq!(
        analysis["sourceAliasIgnoreWarnings"][0]["pattern"],
        "#workspace/frontend/**"
    );

    // Bulk explanations are a report, so dead exports must not fail the run.
    let bulk_output = Command::new(&cli)
        .args([
            "-C",
            path_arg(&fixture),
            "--json",
            "--explain-exports",
            "src/",
        ])
        .output()
        .expect("failed to run codescythe bulk explain");
    assert_eq!(
        bulk_output.status.code(),
        Some(0),
        "{}",
        output_text(&bulk_output)
    );
    let bulk: Value =
        serde_json::from_slice(&bulk_output.stdout).expect("bulk explain stdout should be JSON");
    let statuses = bulk["explainExports"]
        .as_array()
        .expect("explainExports should be an array")
        .iter()
        .map(|result| {
            format!(
                "{}:{}={}",
                result["exportingFile"].as_str().unwrap(),
                result["symbol"].as_str().unwrap(),
                result["status"].as_str().unwrap()
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        ["src/module.ts:dead=dead", "src/module.ts:used=alive"]
    );

    // --fix must conflict with --explain-exports rather than mutating files.
    let conflict_output = Command::new(&cli)
        .args([
            "-C",
            path_arg(&fixture),
            "--fix",
            "--explain-exports",
            "src/",
        ])
        .output()
        .expect("failed to run codescythe conflict check");
    assert_eq!(conflict_output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&conflict_output.stderr).contains("cannot be used with"),
        "{}",
        output_text(&conflict_output)
    );

    let doctor_output = Command::new(&cli)
        .args(["doctor", "-C", path_arg(&fixture), "--json"])
        .output()
        .expect("failed to run codescythe doctor");
    assert_eq!(
        doctor_output.status.code(),
        Some(1),
        "{}",
        output_text(&doctor_output)
    );
    let doctor: Value =
        serde_json::from_slice(&doctor_output.stdout).expect("doctor stdout should be JSON");
    assert_eq!(doctor["summary"]["version"], EXPECTED_SUMMARY_VERSION);
    assert_eq!(doctor["warnings"][0]["code"], "sourceAliasUnresolvedIgnore");

    fs::remove_dir_all(&fixture).unwrap();
}

fn runfile(relative: &str) -> PathBuf {
    let relative = Path::new(relative);
    let mut candidates = Vec::new();

    if let Ok(runfiles_dir) = env::var("RUNFILES_DIR") {
        push_workspace_candidates(&mut candidates, &PathBuf::from(runfiles_dir), relative);
    }

    if let Ok(test_srcdir) = env::var("TEST_SRCDIR") {
        push_workspace_candidates(&mut candidates, &PathBuf::from(test_srcdir), relative);
    }

    if let Ok(current_exe) = env::current_exe() {
        for ancestor in current_exe.ancestors() {
            push_workspace_candidates(&mut candidates, ancestor, relative);
        }
    }

    for candidate in &candidates {
        if candidate.exists() {
            return candidate.clone();
        }
    }

    panic!(
        "failed to locate runfile {}; tried: {}",
        relative.display(),
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
}

fn push_workspace_candidates(candidates: &mut Vec<PathBuf>, root: &Path, relative: &Path) {
    candidates.push(root.join(relative));
    for workspace in [
        env::var("TEST_WORKSPACE").unwrap_or_else(|_| "_main".to_string()),
        "_main".to_string(),
        "codescythe".to_string(),
    ] {
        candidates.push(root.join(workspace).join(relative));
    }
}

fn path_arg(path: &Path) -> &str {
    path.to_str().expect("test paths should be valid UTF-8")
}

fn output_text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn object_keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("value should be an object")
        .keys()
        .cloned()
        .collect()
}

fn string_set(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .expect("value should be an array")
        .iter()
        .map(|value| {
            value
                .as_str()
                .expect("array value should be a string")
                .to_string()
        })
        .collect()
}

fn assert_json_snapshot(name: &str, actual: &[u8], expected_path: &Path) {
    let actual = normalize_json(actual);
    let expected = fs::read_to_string(expected_path)
        .unwrap_or_else(|error| panic!("failed to read {name} snapshot: {error}"));
    assert_eq!(
        actual,
        expected,
        "{name} snapshot changed; expected snapshot at {}",
        expected_path.display()
    );
}

fn normalize_json(source: &[u8]) -> String {
    let value = serde_json::from_slice::<Value>(source).expect("source should be JSON");
    format!(
        "{}\n",
        serde_json::to_string_pretty(&value).expect("value should serialize")
    )
}

fn copy_fixture_to_temp(source: &Path, name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after UNIX_EPOCH")
        .as_nanos();
    let target = env::temp_dir().join(format!(
        "codescythe-e2e-{name}-{}-{nanos}",
        std::process::id()
    ));
    copy_dir(source, &target);
    target
}

fn copy_dir(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let metadata = fs::metadata(entry.path()).unwrap();
        let output = target.join(entry.file_name());
        if metadata.is_dir() {
            copy_dir(&entry.path(), &output);
        } else if metadata.is_file() {
            fs::copy(entry.path(), output).unwrap();
        }
    }
}
