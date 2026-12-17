use super::*;
use std::{env, fs};
use walkdir::WalkDir;

#[test]
fn finds_unused_exports_and_files_in_knip_style_fixture() {
    let (_tempdir, cwd) = fixture_path("knip-export-basics");
    let config = crate::load_config(&cwd, None).unwrap();
    let analysis = analyze_path(&cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.files.contains_key("dangling.ts"));
    assert!(analysis.issues.exports["my-module.ts"].contains_key("unused"));
    assert!(analysis.issues.exports["my-module.ts"].contains_key("default"));
    assert!(analysis.issues.exports["my-namespace.ts"].contains_key("key"));
    assert!(analysis.issues.exports["types.ts"].contains_key("UnusedType"));
    assert!(!analysis.issues.exports.contains_key("index.ts"));
}

#[test]
fn rejects_an_entry_glob_that_matches_no_project_files() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();
    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": ["src/*.entry.ts", "src/missing/**/*.ts"],
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/main.entry.ts", "console.log('entry');\n");

    let config = crate::load_config(cwd, None).unwrap();
    let error = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap_err();
    let message = format!("{error:#}");

    assert!(
        message.contains(
            r#"entry glob "src/missing/**/*.ts" matched no files in the configured project"#
        ),
        "{message}"
    );
}

#[test]
fn expect_error_suppresses_an_expected_unused_file() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/detached.ts",
            "// codescythe-expect-error unused-file -- loaded by framework\nexport const detached = 1;\n",
        ),
    ]);

    assert!(!analysis.issues.files.contains_key("src/detached.ts"));
    assert!(!analysis.issues.exports.contains_key("src/detached.ts"));
    assert_eq!(analysis.counters.files, 0);
    assert_eq!(analysis.counters.exports, 0);
}

#[test]
fn expect_error_requires_a_reason() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/detached.ts",
            "// codescythe-expect-error unused-file\nexport const detached = 1;\n",
        ),
    ]);

    assert_unused_file(&analysis, "src/detached.ts");
}

#[test]
fn expect_error_fails_when_file_becomes_reachable() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();
    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/entry.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(
        cwd,
        "src/entry.ts",
        "import { detached } from './detached';\nconsole.log(detached);\n",
    );
    write_file(
        cwd,
        "src/detached.ts",
        "// codescythe-expect-error unused-file -- loaded by framework\nexport const detached = 1;\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let error = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap_err();
    let message = format!("{error:#}");

    assert!(
        message.contains("unused-file expectation failed"),
        "{message}"
    );
    assert!(message.contains("src/detached.ts"), "{message}");
}

#[test]
fn expect_error_on_a_detached_file_keeps_its_tests_unreported() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/detached.ts",
            "// codescythe-expect-error unused-file -- loaded by framework\nexport const detached = 1;\n",
        ),
        (
            "src/detached.test.ts",
            "import { detached } from './detached';\nconsole.log(detached);\n",
        ),
    ]);

    assert!(
        analysis.issues.files.is_empty(),
        "{:?}",
        analysis.issues.files
    );
    assert!(
        analysis.issues.exports.is_empty(),
        "{:?}",
        analysis.issues.exports
    );
}

#[test]
fn expect_error_is_rejected_on_test_files() {
    for (detached_header, case) in [
        (
            "// codescythe-expect-error unused-file -- loaded by framework\n",
            "detached target",
        ),
        ("", "reachable target"),
    ] {
        let tempdir = tempfile::tempdir().unwrap();
        let cwd = tempdir.path();
        write_file(
            cwd,
            "codescythe.json",
            r#"{
                  "entry": "src/entry.ts",
                  "project": "src/**/*.ts"
                }"#,
        );
        let entry = if detached_header.is_empty() {
            "import { detached } from './detached';\nconsole.log(detached);\n"
        } else {
            "console.log('entry');\n"
        };
        write_file(cwd, "src/entry.ts", entry);
        write_file(
            cwd,
            "src/detached.ts",
            &format!("{detached_header}export const detached = 1;\n"),
        );
        write_file(
            cwd,
            "src/detached.test.ts",
            "// codescythe-expect-error unused-file -- tests the detached file\nimport { detached } from './detached';\nconsole.log(detached);\n",
        );

        let config = crate::load_config(cwd, None).unwrap();
        let error = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap_err();
        let message = format!("{error:#}");

        assert!(
            message.contains("unused-file expectation has no effect on a test file"),
            "{case}: {message}"
        );
        assert!(
            message.contains("src/detached.test.ts"),
            "{case}: {message}"
        );
    }
}

#[cfg(unix)]
#[test]
fn follows_runfiles_style_symlinked_source_directories() {
    let real = tempfile::tempdir().unwrap();
    let runfiles = tempfile::tempdir().unwrap();

    fs::write(
        real.path().join("codescythe.json"),
        r#"{
              "entry": ["app/index.ts"],
              "project": ["app/**/*.ts"]
            }"#,
    )
    .unwrap();
    fs::create_dir(real.path().join("app")).unwrap();
    fs::write(
        real.path().join("app/index.ts"),
        "import { used } from './used';\nconsole.log(used);\n",
    )
    .unwrap();
    fs::write(real.path().join("app/used.ts"), "export const used = 1;\n").unwrap();
    fs::write(real.path().join("app/dead.ts"), "export const dead = 1;\n").unwrap();

    std::os::unix::fs::symlink(
        real.path().join("codescythe.json"),
        runfiles.path().join("codescythe.json"),
    )
    .unwrap();
    std::os::unix::fs::symlink(real.path().join("app"), runfiles.path().join("app")).unwrap();

    let config = crate::load_config(runfiles.path(), None).unwrap();
    let analysis = analyze_path(runfiles.path(), &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.counters.total, 3);
    assert!(analysis.issues.files.contains_key("app/dead.ts"));
    assert!(!analysis.issues.files.contains_key("app/used.ts"));
}

#[cfg(unix)]
#[test]
fn prunes_configured_ignored_directories_before_following_links() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    fs::write(
        cwd.join("codescythe.json"),
        r#"{
              "entry": ["src/main.ts"],
              "project": ["src/**/*.ts"],
              "ignore": [".pnpm", ".pnpm/**"]
            }"#,
    )
    .unwrap();
    fs::create_dir(cwd.join("src")).unwrap();
    fs::write(cwd.join("src/main.ts"), "console.log('entry');\n").unwrap();
    fs::create_dir_all(cwd.join(".pnpm/store/v10/projects")).unwrap();
    std::os::unix::fs::symlink(
        cwd.join("missing-worktree"),
        cwd.join(".pnpm/store/v10/projects/stale"),
    )
    .unwrap();

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.counters.total, 1);
    assert!(analysis.issues.files.is_empty());
}

#[test]
fn applies_gitignore_to_project_discovery_by_default() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": ["src/**/*.ts", "generated/**/*.ts"]
            }"#,
    );
    write_file(
        cwd,
        ".gitignore",
        "generated/\n*.dead.ts\n!src/local.dead.ts\n",
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from './used';\nconsole.log(used);\n",
    );
    write_file(cwd, "src/used.ts", "export const used = 1;\n");
    write_file(cwd, "src/local.dead.ts", "export const dead = 1;\n");
    write_file(cwd, "generated/client.ts", "export const client = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.counters.total, 3);
    assert!(analysis.issues.files.contains_key("src/local.dead.ts"));
    assert!(!analysis.issues.files.contains_key("generated/client.ts"));
}

#[test]
fn discovers_nested_gitignore_files_by_default() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/feature/.gitignore", "ignored.ts\n!kept.ts\n");
    write_file(
        cwd,
        "src/main.ts",
        "import { kept } from './feature/kept';\nconsole.log(kept);\n",
    );
    write_file(cwd, "src/feature/kept.ts", "export const kept = 1;\n");
    write_file(cwd, "src/feature/ignored.ts", "export const ignored = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.counters.total, 2);
    assert!(!analysis.issues.files.contains_key("src/feature/kept.ts"));
    assert!(!analysis.issues.files.contains_key("src/feature/ignored.ts"));
}

#[test]
fn parses_js_files_with_jsx_syntax() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.js",
              "project": "src/**/*.js"
            }"#,
    );
    write_file(
        cwd,
        "src/main.js",
        "import { Button } from './button';\nexport const app = <Button />;\n",
    );
    write_file(cwd, "src/button.js", "export const Button = () => null;\n");
    write_file(cwd, "src/dead.js", "export const dead = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.counters.total, 3);
    assert_unused_file(&analysis, "src/dead.js");
    assert!(!analysis.issues.files.contains_key("src/button.js"));
}

#[test]
fn follows_oxc_resolution_rules_for_project_imports() {
    let (_tempdir, cwd) = fixture_path("oxc-resolution");

    let config = crate::load_config(&cwd, None).unwrap();
    let analysis = analyze_path(&cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert!(analysis.issues.files.contains_key("app/dead.ts"));
    assert!(!analysis.issues.files.contains_key("app/aliased.ts"));
    assert!(!analysis.issues.files.contains_key("app/internal.ts"));
    assert!(!analysis.issues.files.contains_key("app/extension.ts"));
    assert!(!analysis.issues.exports["app/aliased.ts"].contains_key("aliased"));
    assert!(analysis.issues.exports["app/aliased.ts"].contains_key("unusedAliased"));
    assert!(!analysis.issues.exports["app/internal.ts"].contains_key("internal"));
    assert!(analysis.issues.exports["app/internal.ts"].contains_key("unusedInternal"));
    assert!(!analysis.issues.exports["app/extension.ts"].contains_key("extension"));
    assert!(analysis.issues.exports["app/extension.ts"].contains_key("unusedExtension"));
}

#[test]
fn resolves_case_distinct_module_basenames() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": "src/ExploreApisSection.tsx",
              "project": ["src/**/*.ts", "src/**/*.tsx"]
            }"#,
        &[
            (
                "src/ExploreApisSection.tsx",
                "import { ExploreApiCard } from './ExploreApiCard.js';\nconsole.log(ExploreApiCard);\n",
            ),
            (
                "src/ExploreApiCard.tsx",
                "import type { ExploreApiCardConfig } from './exploreApiCard.js';\nexport const ExploreApiCard = (card: ExploreApiCardConfig) => card.id;\n",
            ),
            (
                "src/exploreApiCard.ts",
                "export interface ExploreApiCardConfig { id: string }\n",
            ),
        ],
    );

    assert!(!analysis.issues.files.contains_key("src/ExploreApiCard.tsx"));
    assert_no_unused_export(&analysis, "src/ExploreApiCard.tsx", "ExploreApiCard");
}

#[test]
fn reads_package_json_imports_by_default() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "imports": {
                "#app/*": "./src/*.ts"
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from '#app/used';\nconsole.log(used);\n",
    );
    write_file(cwd, "src/used.ts", "export const used = 1;\n");
    write_file(cwd, "src/unused.ts", "export const unused = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert!(!analysis.issues.files.contains_key("src/used.ts"));
    assert!(analysis.issues.files.contains_key("src/unused.ts"));
    assert!(
        !analysis
            .issues
            .exports
            .get("src/used.ts")
            .is_some_and(|exports| exports.contains_key("used"))
    );
}

#[test]
fn test_entries_do_not_keep_production_files_alive() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": ["src/main.ts", "src/**/*.test.ts"],
              "project": "src/**/*.ts"
            }"#,
        &[
            ("src/main.ts", "console.log('entry');\n"),
            ("src/dead.ts", "export const dead = 1;\n"),
            (
                "src/dead.test.ts",
                "import { dead } from './dead';\nconsole.log(dead);\n",
            ),
        ],
    );

    assert_unused_file(&analysis, "src/dead.ts");
    assert_unused_file(&analysis, "src/dead.test.ts");
}

#[test]
fn test_imports_do_not_keep_exports_alive() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": ["src/main.ts", "src/**/*.spec.ts"],
              "project": "src/**/*.ts",
              "testFilePatterns": "src/**/*.spec.ts"
            }"#,
        &[
            (
                "src/main.ts",
                "import { used } from './module';\nconsole.log(used);\n",
            ),
            (
                "src/module.ts",
                "export const used = 1;\nexport const onlyForTest = 2;\n",
            ),
            (
                "src/module.spec.ts",
                "import { onlyForTest } from './module';\nconsole.log(onlyForTest);\n",
            ),
        ],
    );

    assert_unused_export(&analysis, "src/module.ts", "onlyForTest");
    assert_unused_file(&analysis, "src/module.spec.ts");
}

#[test]
fn spec_entries_keep_exports_alive_by_default() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": ["src/main.ts", "src/**/*.spec.ts"],
              "project": "src/**/*.ts"
            }"#,
        &[
            (
                "src/main.ts",
                "import { used } from './module';\nconsole.log(used);\n",
            ),
            (
                "src/module.ts",
                "export const used = 1;\nexport const onlyForSpec = 2;\n",
            ),
            (
                "src/module.spec.ts",
                "import { onlyForSpec } from './module';\nconsole.log(onlyForSpec);\n",
            ),
        ],
    );

    assert_no_unused_export(&analysis, "src/module.ts", "onlyForSpec");
    assert!(!analysis.issues.files.contains_key("src/module.spec.ts"));
}

#[test]
fn tests_for_live_code_are_kept_as_leaf_files() {
    let analysis = analyze_inline_project(&[
        (
            "src/entry.ts",
            "import { used } from './module';\nconsole.log(used);\n",
        ),
        ("src/module.ts", "export const used = 1;\n"),
        (
            "src/module.test.ts",
            "import { used } from './module';\nconsole.log(used);\n",
        ),
    ]);

    assert!(!analysis.issues.files.contains_key("src/module.test.ts"));
    assert_no_unused_export(&analysis, "src/module.ts", "used");
}

#[test]
fn default_test_file_patterns_mark_removed_file_tests_unused_without_test_entries() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        ("src/dead.ts", "export const dead = 1;\n"),
        (
            "src/dead.test.ts",
            "import { dead } from './dead';\nconsole.log(dead);\n",
        ),
    ]);

    assert_unused_file(&analysis, "src/dead.ts");
    assert_unused_file(&analysis, "src/dead.test.ts");
}

#[test]
fn tests_tied_to_removed_tests_are_also_unused() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        ("src/dead.ts", "export const dead = 1;\n"),
        (
            "src/dead.test.ts",
            "import { dead } from './dead';\nconsole.log(dead);\n",
        ),
        ("src/dead-wrapper.test.ts", "import './dead.test';\n"),
    ]);

    assert_unused_file(&analysis, "src/dead.ts");
    assert_unused_file(&analysis, "src/dead.test.ts");
    assert_unused_file(&analysis, "src/dead-wrapper.test.ts");
}

#[test]
fn namespace_usage_of_test_only_exports_marks_test_unused() {
    let analysis = analyze_inline_project(&[
        (
            "src/entry.ts",
            "import { used } from './module';\nconsole.log(used);\n",
        ),
        (
            "src/module.ts",
            "export const used = 1;\nexport const onlyForTest = 2;\n",
        ),
        (
            "src/module.test.ts",
            "import * as module from './module';\nconsole.log(module.onlyForTest);\n",
        ),
    ]);

    assert_unused_export(&analysis, "src/module.ts", "onlyForTest");
    assert_unused_file(&analysis, "src/module.test.ts");
}

#[test]
fn namespace_jsx_member_usage_marks_exports_used() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": "src/entry.tsx",
              "project": "src/**/*.{ts,tsx}"
            }"#,
        &[
            (
                "src/entry.tsx",
                "import * as UI from './ui';\nexport const App = () => (\n  <UI.Root>\n    <UI.Group.Item />\n  </UI.Root>\n);\n",
            ),
            (
                "src/ui.tsx",
                "export const Root = () => null;\nexport const Group = { Item: () => null };\nexport const Unused = () => null;\n",
            ),
        ],
    );

    assert_no_unused_export(&analysis, "src/ui.tsx", "Root");
    assert_no_unused_export(&analysis, "src/ui.tsx", "Group");
    assert_unused_export(&analysis, "src/ui.tsx", "Unused");
}

#[test]
fn namespace_qualified_type_usage_marks_exports_used() {
    let analysis = analyze_inline_project(&[
        (
            "src/entry.ts",
            "import * as UI from './ui';\nconst props: UI.ItemProps = { id: 'a' };\nconst root: typeof UI.root = UI.root;\nconsole.log(props, root);\n",
        ),
        (
            "src/ui.ts",
            "export type ItemProps = { id: string };\nexport const root = 1;\nexport type UnusedProps = { id: string };\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/ui.ts", "ItemProps");
    assert_no_unused_export(&analysis, "src/ui.ts", "root");
    assert_unused_export(&analysis, "src/ui.ts", "UnusedProps");
}

#[test]
fn internal_exports_used_by_tests_are_kept_alive() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/internal.ts",
            "/** @internal */\nexport const helper = 1;\n/** @internal */\nexport const unusedInternal = 2;\nexport const regular = 3;\n",
        ),
        (
            "src/internal.test.ts",
            "import { helper } from './internal';\nconsole.log(helper);\n",
        ),
    ]);

    assert!(!analysis.issues.files.contains_key("src/internal.ts"));
    assert!(!analysis.issues.files.contains_key("src/internal.test.ts"));
    assert_no_unused_export(&analysis, "src/internal.ts", "helper");
    assert_unused_export(&analysis, "src/internal.ts", "unusedInternal");
    assert_unused_export(&analysis, "src/internal.ts", "regular");
    assert_eq!(analysis.internal_exports_used_by_tests.len(), 1);
    assert_eq!(
        analysis.internal_exports_used_by_tests[0].exporting_file,
        "src/internal.ts"
    );
    assert_eq!(analysis.internal_exports_used_by_tests[0].symbol, "helper");
    assert_eq!(
        analysis.internal_exports_used_by_tests[0].test_importers,
        vec![ExportImportExplanation {
            importer: "src/internal.test.ts".to_string(),
            specifier: "./internal".to_string(),
            reason: ExplanationReason::new(ExplanationReasonCode::TestImportOfInternalExport),
        }]
    );
}

#[test]
fn multiline_internal_jsdoc_marks_export_internal() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/internal.ts",
            "/**\n * @internal\n * Shared with tests.\n */\nexport const helper = 1;\n",
        ),
        (
            "src/internal.test.ts",
            "import { helper } from './internal';\nconsole.log(helper);\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/internal.ts", "helper");
}

#[test]
fn expected_unused_files_keep_internal_exports_alive() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/internal.ts",
            "/** @internal */\nexport const helper = 1;\nexport const regular = 2;\n",
        ),
        (
            "src/staged.ts",
            "// codescythe-expect-error unused-file -- staged\nimport { helper, regular } from './internal';\nconsole.log(helper, regular);\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/internal.ts", "helper");
    assert_unused_export(&analysis, "src/internal.ts", "regular");
}

#[test]
fn internal_annotations_on_local_declarations_apply_to_later_exports() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/internal.ts",
            "/** @internal */\nconst helper = 1;\nexport { helper };\n",
        ),
        (
            "src/internal.test.ts",
            "import { helper } from './internal';\nconsole.log(helper);\n",
        ),
    ]);

    assert!(!analysis.issues.files.contains_key("src/internal.ts"));
    assert_no_unused_export(&analysis, "src/internal.ts", "helper");
}

#[test]
fn non_leading_internal_text_does_not_mark_export_internal() {
    let analysis = analyze_inline_project(&[
        (
            "src/entry.ts",
            "import { used } from './internal';\nconsole.log(used);\n",
        ),
        (
            "src/internal.ts",
            "export const used = 1;\n/** Use @internal helpers carefully. */\nexport const helper = 2;\n",
        ),
        (
            "src/internal.test.ts",
            "import { helper } from './internal';\nconsole.log(helper);\n",
        ),
    ]);

    assert_unused_export(&analysis, "src/internal.ts", "helper");
    assert_unused_file(&analysis, "src/internal.test.ts");
    assert!(analysis.internal_exports_used_by_tests.is_empty());
}

#[test]
fn type_imports_in_tests_mark_test_only_types_unused() {
    let analysis = analyze_inline_project(&[
        (
            "src/entry.ts",
            "import type { UsedType } from './types';\nconst value: UsedType = { value: 1 };\nconsole.log(value);\n",
        ),
        (
            "src/types.ts",
            "export type UsedType = { value: number };\nexport type OnlyForTest = { value: number };\n",
        ),
        (
            "src/types.test.ts",
            "import type { OnlyForTest } from './types';\nconst value: OnlyForTest = { value: 1 };\nconsole.log(value);\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/types.ts", "UsedType");
    assert_unused_export(&analysis, "src/types.ts", "OnlyForTest");
    assert_unused_file(&analysis, "src/types.test.ts");
}

#[test]
fn ignore_exports_used_in_file_can_target_type_exports_only() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": "src/entry.ts",
              "project": "src/**/*.ts",
              "ignoreExportsUsedInFile": { "type": true }
            }"#,
        &[
            (
                "src/entry.ts",
                "import { useThing } from './lib';\nconsole.log(useThing({ delay: 1 }));\n",
            ),
            (
                "src/lib.ts",
                concat!(
                    "export interface Options { delay: number }\n",
                    "interface ListedOptions { delay: number }\n",
                    "export { ListedOptions };\n",
                    "export const DEFAULT_DELAY = 1;\n",
                    "const helper = (options: ListedOptions) => options.delay;\n",
                    "export { helper };\n",
                    "export function useThing(options: Options) {\n",
                    "  return helper(options) + DEFAULT_DELAY;\n",
                    "}\n",
                ),
            ),
        ],
    );

    assert_no_unused_export(&analysis, "src/lib.ts", "Options");
    assert_no_unused_export(&analysis, "src/lib.ts", "ListedOptions");
    assert_unused_export(&analysis, "src/lib.ts", "DEFAULT_DELAY");
    assert_unused_export(&analysis, "src/lib.ts", "helper");
}

#[test]
fn ignore_exports_used_in_file_keeps_merged_value_and_type_declarations_as_values() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": "src/entry.ts",
              "project": "src/**/*.ts",
              "ignoreExportsUsedInFile": { "type": true }
            }"#,
        &[
            (
                "src/entry.ts",
                "import { read } from './lib';\nconsole.log(read());\n",
            ),
            (
                "src/lib.ts",
                concat!(
                    "const Mode = { fast: 'fast' } as const;\n",
                    "type Mode = (typeof Mode)[keyof typeof Mode];\n",
                    "export { Mode };\n",
                    "export function read(): Mode {\n",
                    "  return Mode.fast;\n",
                    "}\n",
                ),
            ),
        ],
    );

    assert_unused_export(&analysis, "src/lib.ts", "Mode");
}

#[test]
fn propagates_used_export_through_already_reached_barrel() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "import './form';\nimport './feature';\n"),
        (
            "src/feature.ts",
            "import { FormCheckbox } from './form';\nconsole.log(FormCheckbox);\n",
        ),
        (
            "src/form/index.ts",
            "export { FormCheckbox } from './FormCheckbox';\n",
        ),
        (
            "src/form/FormCheckbox.ts",
            "export const FormCheckbox = () => null;\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/form/index.ts", "FormCheckbox");
    assert_no_unused_export(&analysis, "src/form/FormCheckbox.ts", "FormCheckbox");
}

#[test]
fn propagates_used_export_through_multi_hop_barrels() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "import './ui';\nimport './feature';\n"),
        (
            "src/feature.ts",
            "import { FormCheckbox } from './ui';\nconsole.log(FormCheckbox);\n",
        ),
        ("src/ui.ts", "export { FormCheckbox } from './form';\n"),
        (
            "src/form/index.ts",
            "export { FormCheckbox } from './FormCheckbox';\n",
        ),
        (
            "src/form/FormCheckbox.ts",
            "export const FormCheckbox = () => null;\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/ui.ts", "FormCheckbox");
    assert_no_unused_export(&analysis, "src/form/index.ts", "FormCheckbox");
    assert_no_unused_export(&analysis, "src/form/FormCheckbox.ts", "FormCheckbox");
}

#[test]
fn propagates_used_export_through_reexport_alias() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "import './form';\nimport './feature';\n"),
        (
            "src/feature.ts",
            "import { Checkbox } from './form';\nconsole.log(Checkbox);\n",
        ),
        (
            "src/form/index.ts",
            "export { FormCheckbox as Checkbox } from './FormCheckbox';\n",
        ),
        (
            "src/form/FormCheckbox.ts",
            "export const FormCheckbox = () => null;\n",
        ),
    ]);

    assert_no_unused_export(&analysis, "src/form/index.ts", "Checkbox");
    assert_no_unused_export(&analysis, "src/form/FormCheckbox.ts", "FormCheckbox");
}

#[test]
fn reachable_reexport_stays_unused_without_named_usage() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "import './form';\n"),
        (
            "src/form/index.ts",
            "export { FormCheckbox } from './FormCheckbox';\n",
        ),
        (
            "src/form/FormCheckbox.ts",
            "export const FormCheckbox = () => null;\n",
        ),
    ]);

    assert_unused_export(&analysis, "src/form/index.ts", "FormCheckbox");
    assert_unused_export(&analysis, "src/form/FormCheckbox.ts", "FormCheckbox");
}

#[test]
fn unreachable_reexport_files_stay_unused() {
    let analysis = analyze_inline_project(&[
        ("src/entry.ts", "console.log('entry');\n"),
        (
            "src/form/index.ts",
            "export { FormCheckbox } from './FormCheckbox';\n",
        ),
        (
            "src/form/FormCheckbox.ts",
            "export const FormCheckbox = () => null;\n",
        ),
    ]);

    assert_unused_file(&analysis, "src/form/index.ts");
    assert_unused_file(&analysis, "src/form/FormCheckbox.ts");
}

#[test]
fn companion_test_imports_keep_test_helpers_reachable() {
    let analysis = analyze_inline_project_with_config(
        r#"{
              "entry": "src/entry.ts",
              "project": "src/**/*.ts",
              "testFilePatterns": "src/**/*.spec.ts"
            }"#,
        &[
            (
                "src/entry.ts",
                "import { formatPrice } from './billing';\nconsole.log(formatPrice(1));\n",
            ),
            (
                "src/billing.ts",
                "export function formatPrice(value: number) { return `$${value}`; }\n",
            ),
            (
                "src/billing.spec.ts",
                "import { formatPrice } from './billing';\nimport { makePrice } from './factory';\nconsole.log(formatPrice(makePrice()));\n",
            ),
            (
                "src/factory.ts",
                "export function makePrice() { return 42; }\n",
            ),
            ("src/unused-helper.ts", "export const unusedHelper = 1;\n"),
        ],
    );

    assert!(!analysis.issues.files.contains_key("src/billing.spec.ts"));
    assert!(!analysis.issues.files.contains_key("src/factory.ts"));
    assert_no_unused_export(&analysis, "src/factory.ts", "makePrice");
    assert_unused_file(&analysis, "src/unused-helper.ts");
}

#[test]
fn entry_reexports_keep_source_files_reachable_when_entry_exports_are_reported() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/index.ts",
              "project": "src/**/*.ts",
              "includeEntryExports": true
            }"#,
    );
    write_file(
        cwd,
        "src/index.ts",
        "export { used } from './used';\nexport * from './namespace';\n",
    );
    write_file(cwd, "src/used.ts", "export const used = 1;\n");
    write_file(cwd, "src/namespace.ts", "export const value = 1;\n");
    write_file(cwd, "src/dead.ts", "export const dead = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(!analysis.issues.files.contains_key("src/used.ts"));
    assert!(!analysis.issues.files.contains_key("src/namespace.ts"));
    assert!(analysis.issues.files.contains_key("src/dead.ts"));
    assert!(analysis.issues.exports["src/index.ts"].contains_key("used"));
}

#[test]
fn reports_unreachable_files_without_parsing_them() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/main.ts", "console.log('entry');\n");
    write_file(cwd, "src/broken.ts", "export const = ;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.files.contains_key("src/broken.ts"));
    assert!(!analysis.issues.exports.contains_key("src/broken.ts"));
}

#[test]
fn explicit_aliases_override_package_json_imports() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": [
                "src/**/*.ts",
                "generated/**/*.ts",
                "wrong/**/*.ts"
              ],
              "aliases": {
                "#generated/*": "./generated/*.ts"
              }
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "imports": {
                "#generated/*": "./wrong/*.ts"
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from '#generated/used';\nconsole.log(used);\n",
    );
    write_file(cwd, "generated/used.ts", "export const used = 1;\n");
    write_file(cwd, "wrong/used.ts", "export const used = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert!(!analysis.issues.files.contains_key("generated/used.ts"));
    assert!(analysis.issues.files.contains_key("wrong/used.ts"));
    assert!(
        !analysis
            .issues
            .exports
            .get("generated/used.ts")
            .is_some_and(|exports| exports.contains_key("used"))
    );
}

#[test]
fn unresolved_import_modes_control_behavior() {
    let report = analyze_missing_import(None).unwrap();
    assert_eq!(
        report.issues.unresolved["src/main.ts"],
        vec!["./missing".to_string()]
    );
    assert_eq!(report.counters.unresolved, 1);

    let ignore = analyze_missing_import(Some("ignore")).unwrap();
    assert!(ignore.issues.unresolved.is_empty());
    assert_eq!(ignore.counters.unresolved, 0);

    let error = analyze_missing_import(Some("error")).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("src/main.ts"));
    assert!(message.contains("./missing"));
}

#[test]
fn ignored_unresolved_patterns_do_not_count_as_issues() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "unresolvedImports": {
                "ignore": ["#virtual_generated/**"]
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import '#virtual_generated/api/foo';\nimport './missing';\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(
        analysis.issues.unresolved["src/main.ts"],
        vec!["./missing".to_string()]
    );
    assert_eq!(analysis.counters.unresolved, 1);
}

#[test]
fn doctor_explains_unresolved_alias_candidates() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": ["src/**/*.ts", "workspace/**/*.ts"]
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "imports": {
                "#workspace/*": "./workspace/*"
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { missing } from '#workspace/frontend/missing.js';\nconsole.log(missing);\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let result = doctor_config(cwd, &config, None).unwrap();

    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.code == "unresolvedImports")
    );
    assert_eq!(result.unresolved_imports.len(), 1);
    let unresolved = &result.unresolved_imports[0];
    assert_eq!(unresolved.importer, "src/main.ts");
    assert_eq!(unresolved.specifier, "#workspace/frontend/missing.js");
    assert_eq!(unresolved.matched_aliases.len(), 1);
    let alias = &unresolved.matched_aliases[0];
    assert_eq!(alias.key, "#workspace/*");
    assert_eq!(alias.target, "./workspace/*");
    assert_eq!(alias.expanded_target, "./workspace/frontend/missing.js");
    assert_eq!(
        alias.candidate_files[0].path,
        "workspace/frontend/missing.ts"
    );
    assert!(!alias.candidate_files[0].exists);
    assert!(!alias.candidate_files[0].in_project);
}

#[test]
fn doctor_reports_internal_exports_used_by_tests() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/main.ts", "console.log('entry');\n");
    write_file(
        cwd,
        "src/internal.ts",
        "/** @internal */\nexport const helper = 1;\n",
    );
    write_file(
        cwd,
        "src/internal.test.ts",
        "import { helper } from './internal';\nconsole.log(helper);\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let result = doctor_config(cwd, &config, None).unwrap();

    assert_eq!(result.internal_exports_used_by_tests.len(), 1);
    assert_eq!(
        result.internal_exports_used_by_tests[0].exporting_file,
        "src/internal.ts"
    );
    assert_eq!(result.internal_exports_used_by_tests[0].symbol, "helper");
}

#[test]
fn verbose_records_ignored_unresolved_patterns_with_samples() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "unresolvedImports": {
                "ignore": ["#virtual_generated/**"]
              }
            }"##,
    );
    write_file(cwd, "src/main.ts", "import '#virtual_generated/api/foo';\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            verbose: true,
            ..AnalysisOptions::default()
        },
    )
    .unwrap();

    let ignored = &analysis.ignored_unresolved_imports_by_pattern["#virtual_generated/**"];
    assert_eq!(ignored.count, 1);
    assert_eq!(
        ignored.samples,
        vec![IgnoredUnresolvedImportSample {
            specifier: "#virtual_generated/api/foo".to_string(),
            importer: "src/main.ts".to_string(),
        }]
    );
    assert_eq!(analysis.counters.ignored_unresolved, 1);
}

#[test]
fn resolves_package_imports_before_unresolved_ignore_patterns() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "unresolvedImports": {
                "ignore": ["#internal"]
              }
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "type": "module",
              "imports": {
                "#internal": "./src/internal.ts"
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from '#internal';\nconsole.log(used);\n",
    );
    write_file(
        cwd,
        "src/internal.ts",
        "export const used = 1;\nexport const unused = 2;\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            verbose: true,
            ..AnalysisOptions::default()
        },
    )
    .unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert!(analysis.ignored_unresolved_imports_by_pattern.is_empty());
    assert_no_unused_export(&analysis, "src/internal.ts", "used");
    assert_unused_export(&analysis, "src/internal.ts", "unused");
}

#[test]
fn resolves_package_import_js_specifiers_to_ts_source() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": ["src/**/*.ts", "workspace/**/*.ts"]
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "type": "module",
              "imports": {
                "#workspace/*": "./workspace/*"
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from '#workspace/frontend/module.js';\nconsole.log(used);\n",
    );
    write_file(
        cwd,
        "workspace/frontend/module.ts",
        "export const used = 1;\nexport const unused = 2;\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert_no_unused_export(&analysis, "workspace/frontend/module.ts", "used");
    assert_unused_export(&analysis, "workspace/frontend/module.ts", "unused");
}

#[test]
fn ignored_package_json_and_tsconfig_do_not_feed_oxc_resolver_metadata() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "workspace/apps/web/e2e/main.ts",
              "project": "workspace/**/*.ts",
              "ignore": [
                "package.json",
                "**/package.json",
                "tsconfig.json",
                "**/tsconfig.json"
              ]
            }"##,
    );
    write_file(
        cwd,
        "workspace/apps/web/e2e/package.json",
        r##"{
              "name": "@example/web-e2e",
              "private": true,
              "imports": {
                "#local/*": "./local/*"
              }
            }"##,
    );
    write_file(
        cwd,
        "workspace/apps/web/e2e/tsconfig.json",
        r##"{
              "compilerOptions": {
                "baseUrl": ".",
                "paths": {
                  "#ts/*": ["local/*"]
                }
              }
            }"##,
    );
    write_file(
        cwd,
        "workspace/apps/web/e2e/main.ts",
        "import { packageUsed } from '#local/package-module.js';\nimport { tsconfigUsed } from '#ts/tsconfig-module.js';\nconsole.log(packageUsed, tsconfigUsed);\n",
    );
    write_file(
        cwd,
        "workspace/apps/web/e2e/local/package-module.ts",
        "export const packageUsed = 1;\n",
    );
    write_file(
        cwd,
        "workspace/apps/web/e2e/local/tsconfig-module.ts",
        "export const tsconfigUsed = 1;\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(
        analysis.issues.unresolved["workspace/apps/web/e2e/main.ts"],
        vec!["#local/package-module.js", "#ts/tsconfig-module.js"]
    );
    assert_unused_file(&analysis, "workspace/apps/web/e2e/local/package-module.ts");
    assert_unused_file(&analysis, "workspace/apps/web/e2e/local/tsconfig-module.ts");
}

#[test]
fn ignored_node_modules_does_not_hide_resolver_package_tsconfig() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "ignore": [
                "node_modules/**",
                "**/node_modules/**"
              ]
            }"##,
    );
    write_file(
        cwd,
        "tsconfig.json",
        r##"{
              "extends": "@example/tsconfig/tsconfig.json"
            }"##,
    );
    write_file(
        cwd,
        "node_modules/@example/tsconfig/package.json",
        r##"{
              "name": "@example/tsconfig",
              "version": "0.0.0"
            }"##,
    );
    write_file(
        cwd,
        "node_modules/@example/tsconfig/tsconfig.json",
        r##"{
              "compilerOptions": {
                "baseUrl": "../../..",
                "paths": {
                  "#shared/*": ["src/shared/*"]
                }
              }
            }"##,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from '#shared/module.js';\nconsole.log(used);\n",
    );
    write_file(
        cwd,
        "src/shared/module.ts",
        "export const used = 1;\nexport const unused = 2;\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert_no_unused_export(&analysis, "src/shared/module.ts", "used");
    assert_unused_export(&analysis, "src/shared/module.ts", "unused");
}

#[test]
fn configured_aliases_still_resolve_when_resolver_metadata_is_ignored() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "workspace/apps/web/e2e/main.ts",
              "project": "workspace/**/*.ts",
              "ignore": [
                "package.json",
                "**/package.json",
                "tsconfig.json",
                "**/tsconfig.json"
              ],
              "aliases": {
                "#workspace/*": "./workspace/*"
              }
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "imports": {
                "#workspace/*": "./workspace/wrong-package/*"
              }
            }"##,
    );
    write_file(
        cwd,
        "tsconfig.json",
        r##"{
              "compilerOptions": {
                "baseUrl": ".",
                "paths": {
                  "#workspace/*": ["workspace/wrong-tsconfig/*"]
                }
              }
            }"##,
    );
    write_file(
        cwd,
        "workspace/apps/web/e2e/main.ts",
        "import { used } from '#workspace/frontend/module.js';\nconsole.log(used);\n",
    );
    write_file(
        cwd,
        "workspace/frontend/module.ts",
        "export const used = 1;\nexport const unused = 2;\n",
    );
    write_file(
        cwd,
        "workspace/wrong-package/frontend/module.ts",
        "export const used = 1;\n",
    );
    write_file(
        cwd,
        "workspace/wrong-tsconfig/frontend/module.ts",
        "export const used = 1;\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.unresolved.is_empty());
    assert_no_unused_export(&analysis, "workspace/frontend/module.ts", "used");
    assert_unused_export(&analysis, "workspace/frontend/module.ts", "unused");
    assert_unused_file(&analysis, "workspace/wrong-package/frontend/module.ts");
    assert_unused_file(&analysis, "workspace/wrong-tsconfig/frontend/module.ts");
}

#[test]
fn warns_when_unresolved_ignore_overlaps_source_alias() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "unresolvedImports": {
                "ignore": ["#workspace/frontend/**"]
              }
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "imports": {
                "#workspace/*": "./workspace/*.ts"
              }
            }"##,
    );
    write_file(cwd, "src/main.ts", "console.log('entry');\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.source_alias_ignore_warnings.len(), 1);
    assert_eq!(
        analysis.source_alias_ignore_warnings[0].pattern,
        "#workspace/frontend/**"
    );
    assert_eq!(
        analysis.source_alias_ignore_warnings[0].alias,
        "#workspace/*"
    );
    assert!(analysis.source_alias_ignore_warnings[0].fix_blocking);
}

#[test]
fn marks_asset_query_source_alias_ignore_as_non_fix_blocking() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r##"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "unresolvedImports": {
                "ignore": ["#workspace/frontend/**/sprite.generated.svg?raw"]
              }
            }"##,
    );
    write_file(
        cwd,
        "package.json",
        r##"{
              "imports": {
                "#workspace/*": "./workspace/*.ts"
              }
            }"##,
    );
    write_file(cwd, "src/main.ts", "console.log('entry');\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(analysis.source_alias_ignore_warnings.len(), 1);
    assert_eq!(
        analysis.source_alias_ignore_warnings[0].pattern,
        "#workspace/frontend/**/sprite.generated.svg?raw"
    );
    assert_eq!(
        analysis.source_alias_ignore_warnings[0].alias,
        "#workspace/*"
    );
    assert!(!analysis.source_alias_ignore_warnings[0].fix_blocking);
}

#[test]
fn verbose_explains_unused_exports_with_skipped_importers() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts",
              "testFilePatterns": "src/**/*.spec.ts"
            }"#,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from './module';\nconsole.log(used);\n",
    );
    write_file(
        cwd,
        "src/module.ts",
        "export const used = 1;\nexport const onlyForTest = 2;\n",
    );
    write_file(
        cwd,
        "src/module.spec.ts",
        "import { onlyForTest } from './module';\nconsole.log(onlyForTest);\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            verbose: true,
            ..AnalysisOptions::default()
        },
    )
    .unwrap();

    let explanation = analysis.issues.exports["src/module.ts"]["onlyForTest"]
        .explanation
        .as_ref()
        .unwrap();
    assert!(explanation.file_reachable);
    assert!(explanation.importers_considered.is_empty());
    assert_eq!(
        explanation.importers_skipped,
        vec![SkippedImporterExplanation {
            importer: "src/module.spec.ts".to_string(),
            specifier: "./module".to_string(),
            reason: ExplanationReason::new(ExplanationReasonCode::TestFileLeaf),
        }]
    );
}

#[test]
fn explain_reports_internal_test_usage_as_considered() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/main.ts", "console.log('entry');\n");
    write_file(
        cwd,
        "src/internal.ts",
        "/** @internal */\nexport const helper = 1;\n",
    );
    write_file(
        cwd,
        "src/internal.test.ts",
        "import { helper } from './internal';\nconsole.log(helper);\n",
    );

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            explain_export: Some(ExplainExportRequest {
                file: "src/internal.ts".to_string(),
                symbol: "helper".to_string(),
            }),
            ..AnalysisOptions::default()
        },
    )
    .unwrap();

    let result = analysis.explain_export.as_ref().unwrap();
    assert_eq!(result.status, ExplainExportStatus::Alive);
    assert_eq!(
        result.reason,
        ExplanationReason::new(ExplanationReasonCode::InternalExportUsedByTests)
    );
    let explanation = result.explanation.as_ref().unwrap();
    assert!(explanation.internal);
    assert_eq!(
        explanation.importers_considered,
        vec![ExportImportExplanation {
            importer: "src/internal.test.ts".to_string(),
            specifier: "./internal".to_string(),
            reason: ExplanationReason::new(ExplanationReasonCode::TestImportOfInternalExport),
        }]
    );
    assert!(explanation.importers_skipped.is_empty());
}

#[test]
fn explain_exports_reports_every_export_under_a_directory_in_one_pass() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import Button, { Icon } from './components/button';\n\
         import * as Ns from './components/menu';\n\
         import { other } from './components-extra';\n\
         console.log(Button, Icon, Ns.Menu, other);\n",
    );
    write_file(
        cwd,
        "src/components/button.ts",
        "export default 1;\nexport const Icon = 2;\nexport const Dead = 3;\n",
    );
    write_file(cwd, "src/components/menu.ts", "export const Menu = 1;\n");
    // Shares the selector as a string prefix but is not under the directory.
    write_file(cwd, "src/components-extra.ts", "export const other = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            explain_exports: Some("./src/components/".to_string()),
            ..AnalysisOptions::default()
        },
    )
    .unwrap();

    let results = analysis.explain_exports.as_ref().unwrap();
    let summary = results
        .iter()
        .map(|result| {
            (
                format!("{}:{}", result.exporting_file, result.symbol),
                result.status,
                result
                    .explanation
                    .as_ref()
                    .map(|explanation| {
                        explanation
                            .importers_considered
                            .iter()
                            .map(|importer| (importer.importer.clone(), importer.reason.code))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        vec![
            (
                "src/components/button.ts:Dead".to_string(),
                ExplainExportStatus::Dead,
                vec![],
            ),
            (
                "src/components/button.ts:Icon".to_string(),
                ExplainExportStatus::Alive,
                vec![(
                    "src/main.ts".to_string(),
                    ExplanationReasonCode::NamedImport
                )],
            ),
            (
                "src/components/button.ts:default".to_string(),
                ExplainExportStatus::Alive,
                vec![(
                    "src/main.ts".to_string(),
                    ExplanationReasonCode::NamedImport
                )],
            ),
            (
                "src/components/menu.ts:Menu".to_string(),
                ExplainExportStatus::Alive,
                vec![(
                    "src/main.ts".to_string(),
                    ExplanationReasonCode::NamespaceMemberAccess
                )],
            ),
        ]
    );
    assert!(analysis.explain_export.is_none());
}

#[test]
fn explain_exports_rejects_a_path_that_matches_no_project_files() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/main.ts", "console.log('entry');\n");

    let config = crate::load_config(cwd, None).unwrap();
    let error = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            explain_exports: Some("src/missing".to_string()),
            ..AnalysisOptions::default()
        },
    )
    .unwrap_err();

    assert!(
        error.to_string().contains("matched no project files"),
        "{error:#}"
    );
}

#[test]
fn explain_exports_rejects_empty_root_slash_and_outside_selectors() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(cwd, "src/main.ts", "export const a = 1;
");

    let config = crate::load_config(cwd, None).unwrap();
    for bad in ["", "   ", "/", "../outside"] {
        let error = analyze_path(
            cwd,
            &config,
            AnalysisOptions {
                explain_exports: Some(bad.to_string()),
                ..AnalysisOptions::default()
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("must not be empty")
                || error.to_string().contains("outside project root"),
            "selector {bad:?} produced unexpected error: {error:#}"
        );
    }
}

#[test]
fn explain_exports_supports_single_file_root_and_unparseable_files() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(
        cwd,
        "src/main.ts",
        "import { used } from './util';
console.log(used);
",
    );
    write_file(cwd, "src/util.ts", "export const used = 1;
");
    write_file(cwd, "src/broken.ts", "export const = ;;;
");

    let config = crate::load_config(cwd, None).unwrap();

    // Single-file selector with internal normalization
    let single = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            explain_exports: Some("src/foo/../util.ts".to_string()),
            ..AnalysisOptions::default()
        },
    )
    .unwrap();
    let single_results = single.explain_exports.as_ref().unwrap();
    assert_eq!(single_results.len(), 1);
    assert_eq!(single_results[0].exporting_file, "src/util.ts");
    assert_eq!(single_results[0].symbol, "used");
    assert_eq!(single_results[0].status, ExplainExportStatus::Alive);

    // Root '.' selector includes the unparseable file under symbol '*'
    let all = analyze_path(
        cwd,
        &config,
        AnalysisOptions {
            explain_exports: Some(".".to_string()),
            ..AnalysisOptions::default()
        },
    )
    .unwrap();
    let broken = all
        .explain_exports
        .as_ref()
        .unwrap()
        .iter()
        .find(|result| result.exporting_file == "src/broken.ts")
        .expect("unparseable file should be reported");
    assert_eq!(broken.symbol, "*");
    assert_eq!(broken.status, ExplainExportStatus::FileUnused);
    assert_eq!(broken.reason.code, ExplanationReasonCode::FileUnparseable);
}

#[test]
fn only_import_meta_glob_marks_globbed_files_reachable() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    write_file(
        cwd,
        "src/main.ts",
        r#"const holder = { meta: { glob: (_pattern: string) => ({}) } };
holder.meta.glob("./routes/*.ts");
"#,
    );
    write_file(cwd, "src/routes/home.ts", "export const route = 1;\n");

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert!(analysis.issues.files.contains_key("src/routes/home.ts"));
}

#[test]
fn reports_missing_local_imports() {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();

    fs::create_dir_all(cwd.join("app")).unwrap();
    fs::write(
        cwd.join("codescythe.json"),
        r#"{
              "entry": "app/index.ts",
              "project": "app/**/*.ts"
            }"#,
    )
    .unwrap();
    fs::write(
        cwd.join("app/index.ts"),
        r#"import './missing';
import missingExternal from 'missing-external';
import missingExternalSubpath from 'missing-external/subpath';

console.log(missingExternal, missingExternalSubpath);
"#,
    )
    .unwrap();

    let config = crate::load_config(cwd, None).unwrap();
    let analysis = analyze_path(cwd, &config, AnalysisOptions::default()).unwrap();

    assert_eq!(
        analysis.issues.unresolved["app/index.ts"],
        vec!["./missing".to_string()]
    );
}

#[test]
fn query_somepath_tracks_named_export_edges() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import { used } from './module';\nconsole.log(used);\n",
            ),
            ("src/module.ts", "export const used = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/main.ts".to_string(),
            to: "src/module.ts:used".to_string(),
        },
    );

    assert_eq!(result.paths.len(), 1);
    assert_eq!(
        result.paths[0]
            .nodes
            .iter()
            .map(query_node_label)
            .collect::<Vec<_>>(),
        vec!["src/main.ts", "src/module.ts:used"]
    );
    assert_eq!(result.paths[0].edges[0].kind, QueryEdgeKind::NamedImport);
    assert_eq!(result.diagnostics.source_match_count, 1);
    assert_eq!(result.diagnostics.target_match_count, 1);
    assert_eq!(result.diagnostics.reachable_from_source_count, 3);
    assert_eq!(result.diagnostics.reachable_to_target_count, 2);
    assert_eq!(result.diagnostics.path_node_count, 2);
    assert_eq!(result.diagnostics.path_edge_count, 1);
    assert_eq!(result.diagnostics.graph_node_count, 3);
    assert_eq!(result.diagnostics.graph_edge_count, 2);
    assert_eq!(result.diagnostics.unresolved_import_count, 0);

    let mermaid = render_query_mermaid(&result);
    assert!(mermaid.contains("flowchart LR"));
    assert!(mermaid.contains("src/main.ts"));
    assert!(mermaid.contains("src/module.ts:used"));
    assert!(mermaid.contains("named import ./module:used"));

    let svg = render_query_svg(&result).unwrap();
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("src/module.ts:used"), "{svg}");
}

#[test]
fn query_somepath_distinguishes_dynamic_import_from_direct_import() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "const { used } = await import('./module');\nconsole.log(used);\n",
            ),
            ("src/module.ts", "export const used = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/main.ts".to_string(),
            to: "src/module.ts:used".to_string(),
        },
    );

    assert_eq!(result.paths.len(), 1);
    assert_eq!(result.paths[0].edges[0].kind, QueryEdgeKind::DynamicImport);
    assert!(
        result.paths[0]
            .edges
            .iter()
            .all(|edge| edge.kind != QueryEdgeKind::NamedImport)
    );

    let mermaid = render_query_mermaid(&result);
    assert!(mermaid.contains("dynamic import ./module:used"));
    assert!(!mermaid.contains("named import ./module:used"));
}

#[test]
fn query_allpaths_keeps_dynamic_namespace_import_dynamic() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "const module = await import('./module');\nconsole.log(module.used);\n",
            ),
            ("src/module.ts", "export const used = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Allpaths,
            from: "src/main.ts".to_string(),
            to: "src/module.ts:used".to_string(),
        },
    );

    let graph = result.graph.expect("allpaths should return a graph");
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == QueryEdgeKind::DynamicImport && edge.to == "export:src/module.ts:used"
    }));
    assert!(graph.edges.iter().all(|edge| {
        !matches!(
            edge.kind,
            QueryEdgeKind::SideEffectImport | QueryEdgeKind::NamespaceMember
        )
    }));
}

#[test]
fn query_somepath_preserves_dynamic_import_in_deeper_path() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import { load } from './loader';\nvoid load();\n",
            ),
            (
                "src/loader.ts",
                "export async function load() {\n  const { used } = await import('./module');\n  return used;\n}\n",
            ),
            ("src/module.ts", "export const used = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/main.ts".to_string(),
            to: "src/module.ts:used".to_string(),
        },
    );

    assert_eq!(result.paths.len(), 1);
    assert_eq!(
        result.paths[0]
            .edges
            .iter()
            .map(|edge| edge.kind)
            .collect::<Vec<_>>(),
        vec![
            QueryEdgeKind::NamedImport,
            QueryEdgeKind::ExportDefinition,
            QueryEdgeKind::DynamicImport,
        ]
    );
    assert_eq!(
        result.paths[0]
            .nodes
            .iter()
            .map(query_node_label)
            .collect::<Vec<_>>(),
        vec![
            "src/main.ts",
            "src/loader.ts:load",
            "src/loader.ts",
            "src/module.ts:used",
        ]
    );
}

#[test]
fn query_allpaths_distinguishes_direct_and_deeper_dynamic_routes() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import { used } from './module';\nimport { load } from './loader';\nconsole.log(used);\nvoid load();\n",
            ),
            (
                "src/loader.ts",
                "export async function load() {\n  const { used } = await import('./module');\n  return used;\n}\n",
            ),
            ("src/module.ts", "export const used = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Allpaths,
            from: "src/main.ts".to_string(),
            to: "src/module.ts:used".to_string(),
        },
    );

    let graph = result.graph.expect("allpaths should return a graph");
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == QueryEdgeKind::NamedImport
            && edge.importer.as_deref() == Some("src/main.ts")
            && edge.to == "export:src/module.ts:used"
    }));
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == QueryEdgeKind::DynamicImport
            && edge.importer.as_deref() == Some("src/loader.ts")
            && edge.to == "export:src/module.ts:used"
    }));
}

#[test]
fn query_allpaths_distinguishes_type_only_and_dynamic_imports() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import type { Props } from './panel';\ntype PanelProps = Props;\nvoid import('./panel');\n",
            ),
            (
                "src/panel.ts",
                "export type Props = { open: boolean };\nexport const Panel = 1;\n",
            ),
        ],
        QueryRequest {
            kind: QueryKind::Allpaths,
            from: "src/main.ts".to_string(),
            to: "src/panel.ts:Props".to_string(),
        },
    );

    let graph = result.graph.expect("allpaths should return a graph");
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == QueryEdgeKind::TypeImport && edge.to == "export:src/panel.ts:Props"
    }));
    assert!(graph.edges.iter().any(|edge| {
        edge.kind == QueryEdgeKind::DynamicImport && edge.to == "export:src/panel.ts:Props"
    }));
    assert!(
        graph
            .edges
            .iter()
            .all(|edge| edge.kind != QueryEdgeKind::NamedImport)
    );

    let json = serde_json::to_value(&graph).unwrap();
    assert!(
        json["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["kind"] == "typeImport")
    );
}

#[test]
fn query_distinguishes_inline_type_and_value_import_specifiers() {
    let files = &[
        (
            "src/main.ts",
            "import { type Props, value } from './module';\nconsole.log(value);\ntype LocalProps = Props;\n",
        ),
        (
            "src/module.ts",
            "export type Props = { value: number };\nexport const value = 1;\n",
        ),
    ];
    let request = |symbol: &str| QueryRequest {
        kind: QueryKind::Somepath,
        from: "src/main.ts".to_string(),
        to: format!("src/module.ts:{symbol}"),
    };

    let type_result = query_inline_project(files, request("Props"));
    assert_eq!(
        type_result.paths[0].edges[0].kind,
        QueryEdgeKind::TypeImport
    );

    let value_result = query_inline_project(files, request("value"));
    assert_eq!(
        value_result.paths[0].edges[0].kind,
        QueryEdgeKind::NamedImport
    );
}

#[test]
fn query_marks_type_only_namespace_imports() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import type * as Types from './types';\ntype Props = Types.Props;\n",
            ),
            ("src/types.ts", "export type Props = { open: boolean };\n"),
        ],
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/main.ts".to_string(),
            to: "src/types.ts".to_string(),
        },
    );

    assert_eq!(result.paths.len(), 1);
    assert_eq!(result.paths[0].edges[0].kind, QueryEdgeKind::TypeImport);

    let mermaid = render_query_mermaid(&result);
    assert!(mermaid.contains("type-only import ./types"));
    assert!(!mermaid.contains("side-effect import ./types"));
}

#[test]
fn import_conflicts_reports_runtime_static_and_dynamic_importers() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import { value } from './module';\nvoid import('./module');\nconsole.log(value);\n",
        ),
        (
            "src/module.ts",
            "export const value = 1;\nexport const other = 2;\n",
        ),
    ]);

    assert_eq!(result.scanned_file_count, 2);
    assert_eq!(result.entrypoint_count, 1);
    assert_eq!(result.conflicts.len(), 1);
    let conflict = &result.conflicts[0];
    assert_eq!(conflict.target, "src/module.ts");
    assert_eq!(
        conflict.runtime_static_imports,
        vec![ImportConflictEdge {
            importer: "src/main.ts".to_string(),
            specifier: "./module".to_string(),
            kind: QueryEdgeKind::NamedImport,
        }]
    );
    assert_eq!(
        conflict.dynamic_imports,
        vec![ImportConflictEdge {
            importer: "src/main.ts".to_string(),
            specifier: "./module".to_string(),
            kind: QueryEdgeKind::DynamicImport,
        }]
    );
    assert_eq!(conflict.entrypoint_route.entrypoint, "src/main.ts");
    assert_eq!(
        conflict
            .entrypoint_route
            .runtime_static_path
            .nodes
            .last()
            .unwrap()
            .path,
        "src/module.ts"
    );
    assert_eq!(
        conflict
            .entrypoint_route
            .dynamic_path
            .edges
            .last()
            .unwrap()
            .kind,
        QueryEdgeKind::DynamicImport
    );
}

#[test]
fn import_conflicts_ignores_type_only_and_dynamic_imports() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import type { Props } from './module';\ntype LocalProps = Props;\nvoid import('./module');\n",
        ),
        (
            "src/module.ts",
            "export type Props = { value: number };\nexport const value = 1;\n",
        ),
    ]);

    assert!(result.conflicts.is_empty());
}

#[test]
fn import_conflicts_ignores_type_only_reexports() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import { load } from './wrapper';\nvoid load();\n",
        ),
        (
            "src/wrapper.ts",
            "export type { Props } from './named';\n\
             export type * from './star';\n\
             export type * as Types from './namespace';\n\
             export const load = () => Promise.all([\n\
               import('./named'),\n\
               import('./star'),\n\
               import('./namespace'),\n\
             ]);\n",
        ),
        (
            "src/named.ts",
            "export type Props = { value: number };\nexport const value = 1;\n",
        ),
        (
            "src/star.ts",
            "export type StarProps = { value: number };\nexport const value = 1;\n",
        ),
        (
            "src/namespace.ts",
            "export type NamespaceProps = { value: number };\nexport const value = 1;\n",
        ),
    ]);

    assert!(result.conflicts.is_empty());
}

#[test]
fn import_conflicts_suppresses_annotated_static_preloads() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict -- dedicated entrypoint preload\n\
             import { value } from './module';\n\
             void import('./module');\n\
             console.log(value);\n",
        ),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert!(result.conflicts.is_empty());
    assert_eq!(result.suppressed_conflict_count, 1);
}

#[test]
fn import_conflicts_require_suppression_reason() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict\n\
             import { value } from './module';\n\
             void import('./module');\n\
             console.log(value);\n",
        ),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.suppressed_conflict_count, 0);
}

#[test]
fn import_conflicts_keep_unsuppressed_static_paths() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict -- dedicated entrypoint preload\n\
             import { value } from './module';\n\
             import './other';\n\
             void import('./module');\n\
             console.log(value);\n",
        ),
        (
            "src/other.ts",
            "import { value } from './module';\nconsole.log(value);\n",
        ),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.suppressed_conflict_count, 0);
    assert_eq!(
        result.conflicts[0].runtime_static_imports,
        vec![ImportConflictEdge {
            importer: "src/other.ts".to_string(),
            specifier: "./module".to_string(),
            kind: QueryEdgeKind::NamedImport,
        }]
    );
}

#[test]
fn import_conflict_suppressions_keep_downstream_static_reachability() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict -- dedicated entrypoint preload\n\
             import { preload } from './module';\n\
             void import('./child');\n\
             preload();\n",
        ),
        (
            "src/module.ts",
            "import { child } from './child';\nexport const preload = () => child;\n",
        ),
        ("src/child.ts", "export const child = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.conflicts[0].target, "src/child.ts");
    assert_eq!(result.suppressed_conflict_count, 0);
}

#[test]
fn import_conflict_preloads_suppress_target_and_downstream_static_reachability() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict-preload -- dedicated route preload\n\
             import { preload } from './module';\n\
             void import('./module');\n\
             void import('./child');\n\
             preload();\n",
        ),
        (
            "src/module.ts",
            "import { child } from './child';\nexport const preload = () => child;\n",
        ),
        ("src/child.ts", "export const child = 1;\n"),
    ]);

    assert!(result.conflicts.is_empty());
    assert_eq!(result.suppressed_conflict_count, 2);
}

#[test]
fn import_conflict_preloads_require_suppression_reason() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict-preload\n\
             import { preload } from './module';\n\
             void import('./child');\n\
             preload();\n",
        ),
        (
            "src/module.ts",
            "import { child } from './child';\nexport const preload = () => child;\n",
        ),
        ("src/child.ts", "export const child = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.conflicts[0].target, "src/child.ts");
    assert_eq!(result.suppressed_conflict_count, 0);
}

#[test]
fn import_conflict_preloads_keep_alternate_static_paths() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "// codescythe-ignore-next-line import-conflict-preload -- dedicated route preload\n\
             import { preload } from './module';\n\
             import { eager } from './other';\n\
             void import('./child');\n\
             preload();\n\
             eager();\n",
        ),
        (
            "src/module.ts",
            "import { child } from './child';\nexport const preload = () => child;\n",
        ),
        (
            "src/other.ts",
            "import { child } from './child';\nexport const eager = () => child;\n",
        ),
        ("src/child.ts", "export const child = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(
        result.conflicts[0].runtime_static_imports,
        vec![ImportConflictEdge {
            importer: "src/other.ts".to_string(),
            specifier: "./child".to_string(),
            kind: QueryEdgeKind::NamedImport,
        }]
    );
    assert_eq!(result.suppressed_conflict_count, 0);
}

#[test]
fn import_conflict_preloads_keep_other_entrypoint_paths() {
    let result = import_conflicts_inline_project_with_config(
        r#"{
          "entry": ["src/preload-entry.ts", "src/app-entry.ts"],
          "project": "src/**/*.ts"
        }"#,
        &[
            (
                "src/preload-entry.ts",
                "// codescythe-ignore-next-line import-conflict-preload -- dedicated route preload\n\
                 import { preload } from './module';\n\
                 void import('./child');\n\
                 preload();\n",
            ),
            (
                "src/app-entry.ts",
                "import { child } from './child';\n\
                 void import('./child');\n\
                 console.log(child);\n",
            ),
            (
                "src/module.ts",
                "import { child } from './child';\nexport const preload = () => child;\n",
            ),
            ("src/child.ts", "export const child = 1;\n"),
        ],
    );

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(
        result.conflicts[0].entrypoint_route.entrypoint,
        "src/app-entry.ts"
    );
    assert_eq!(result.suppressed_conflict_count, 0);
}

#[test]
fn import_conflicts_ignores_test_only_imports() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import { value } from './module';\nconsole.log(value);\n",
        ),
        ("src/module.test.ts", "void import('./module');\n"),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert!(result.conflicts.is_empty());
}

#[test]
fn import_conflicts_reports_deeper_static_importers() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import './eager';\nimport { load } from './loader';\nvoid load();\n",
        ),
        (
            "src/eager.ts",
            "import { value } from './module';\nconsole.log(value);\n",
        ),
        (
            "src/loader.ts",
            "export async function load() {\n  return import('./module');\n}\n",
        ),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.conflicts[0].target, "src/module.ts");
    assert_eq!(
        result.conflicts[0].runtime_static_imports[0].importer,
        "src/eager.ts"
    );
    assert_eq!(
        result.conflicts[0].dynamic_imports[0].importer,
        "src/loader.ts"
    );
    let route = &result.conflicts[0].entrypoint_route;
    assert_eq!(route.entrypoint, "src/main.ts");
    assert_eq!(
        route.runtime_static_path.nodes.first().unwrap().path,
        "src/main.ts"
    );
    assert_eq!(
        route.runtime_static_path.nodes.last().unwrap().path,
        "src/module.ts"
    );
    assert_eq!(
        route.dynamic_path.nodes.last().unwrap().path,
        "src/module.ts"
    );
    assert_eq!(
        route.dynamic_path.edges.last().unwrap().kind,
        QueryEdgeKind::DynamicImport
    );
}

#[test]
fn import_conflicts_follow_static_reexport_path_from_entrypoint() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import { value } from './barrel';\nvoid import('./module');\nconsole.log(value);\n",
        ),
        ("src/barrel.ts", "export { value } from './module';\n"),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    let route = &result.conflicts[0].entrypoint_route;
    assert_eq!(route.entrypoint, "src/main.ts");
    assert!(
        route
            .runtime_static_path
            .edges
            .iter()
            .any(|edge| edge.kind == QueryEdgeKind::ReExport)
    );
    assert_eq!(
        route.runtime_static_path.nodes.last().unwrap().path,
        "src/module.ts"
    );
}

#[test]
fn import_conflicts_require_same_entrypoint_reachability() {
    let result = import_conflicts_inline_project_with_config(
        r#"{
          "entry": ["src/eager-entry.ts", "src/lazy-entry.ts"],
          "project": "src/**/*.ts"
        }"#,
        &[
            (
                "src/eager-entry.ts",
                "import { value } from './module';\nconsole.log(value);\n",
            ),
            ("src/lazy-entry.ts", "void import('./module');\n"),
            ("src/module.ts", "export const value = 1;\n"),
        ],
    );

    assert_eq!(result.entrypoint_count, 2);
    assert!(result.conflicts.is_empty());
}

#[test]
fn import_conflicts_report_each_conflicting_entrypoint_route() {
    let result = import_conflicts_inline_project_with_config(
        r#"{
          "entry": ["src/a.ts", "src/b.ts"],
          "project": "src/**/*.ts"
        }"#,
        &[
            (
                "src/a.ts",
                "import { value } from './module';\nvoid import('./module');\nconsole.log(value);\n",
            ),
            (
                "src/b.ts",
                "import { value } from './module';\nvoid import('./module');\nconsole.log(value);\n",
            ),
            ("src/module.ts", "export const value = 1;\n"),
        ],
    );

    assert_eq!(result.conflicts.len(), 1);
    let conflict = &result.conflicts[0];
    assert_eq!(conflict.entrypoint_route.entrypoint, "src/a.ts");
    assert_eq!(conflict.entrypoints, vec!["src/a.ts", "src/b.ts"]);
    assert_eq!(conflict.alternate_entrypoint_route_count, 1);
    assert_eq!(
        conflict
            .alternate_entrypoint_routes
            .iter()
            .map(|route| route.entrypoint.as_str())
            .collect::<Vec<_>>(),
        vec!["src/b.ts"]
    );
}

#[test]
fn import_conflicts_follow_nested_dynamic_path_from_entrypoint() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import { value } from './module';\nvoid import('./loader');\nconsole.log(value);\n",
        ),
        (
            "src/loader.ts",
            "export async function load() {\n  return import('./module');\n}\nvoid load();\n",
        ),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert_eq!(result.conflicts.len(), 1);
    let dynamic_kinds = result.conflicts[0]
        .entrypoint_route
        .dynamic_path
        .edges
        .iter()
        .filter(|edge| edge.kind == QueryEdgeKind::DynamicImport)
        .count();
    assert_eq!(dynamic_kinds, 2);
}

#[test]
fn import_conflicts_ignore_unreachable_dynamic_importers() {
    let result = import_conflicts_inline_project(&[
        (
            "src/main.ts",
            "import { value } from './module';\nconsole.log(value);\n",
        ),
        (
            "src/unreachable-loader.ts",
            "export function load() {\n  return import('./module');\n}\n",
        ),
        ("src/module.ts", "export const value = 1;\n"),
    ]);

    assert!(result.conflicts.is_empty());
}

#[test]
fn query_somepath_returns_one_path_per_reachable_directory_file() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import { a } from './deps/a';\nimport './deps/b';\nconsole.log(a);\n",
            ),
            ("src/deps/a.ts", "export const a = 1;\n"),
            ("src/deps/b.ts", "console.log('b');\n"),
            ("src/deps/dead.ts", "export const dead = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/main.ts".to_string(),
            to: "src/deps/".to_string(),
        },
    );

    let targets = result
        .paths
        .iter()
        .filter_map(|path| path.nodes.last())
        .map(query_node_label)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        targets,
        BTreeSet::from(["src/deps/a.ts".to_string(), "src/deps/b.ts".to_string()])
    );
    assert_eq!(result.diagnostics.target_match_count, 3);
    assert_eq!(result.diagnostics.path_node_count, 4);
    assert_eq!(result.diagnostics.path_edge_count, 3);
}

#[test]
fn query_allpaths_returns_path_subgraph_without_dead_edges() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import { used } from './module';\nimport { live } from './live';\nconsole.log(used, live);\n",
            ),
            ("src/module.ts", "export const used = 1;\n"),
            ("src/live.ts", "export const live = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Allpaths,
            from: "src/main.ts".to_string(),
            to: "src/module.ts".to_string(),
        },
    );

    let graph = result.graph.expect("allpaths should return a graph");
    assert_eq!(
        graph
            .nodes
            .iter()
            .map(query_node_label)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "src/main.ts".to_string(),
            "src/module.ts".to_string(),
            "src/module.ts:used".to_string(),
        ])
    );
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.kind == QueryEdgeKind::NamedImport)
    );
    assert!(
        graph
            .edges
            .iter()
            .any(|edge| edge.kind == QueryEdgeKind::ExportDefinition)
    );
    assert!(
        graph.nodes.iter().all(|node| node.path != "src/live.ts"),
        "unrelated live import should not be part of the path subgraph"
    );
    assert_eq!(result.diagnostics.path_node_count, graph.nodes.len());
    assert_eq!(result.diagnostics.path_edge_count, graph.edges.len());
}

#[test]
fn query_no_path_reports_matched_endpoints_and_reachability() {
    let result = query_inline_project(
        &[
            (
                "src/main.ts",
                "import { live } from './live';\nconsole.log(live);\n",
            ),
            ("src/live.ts", "export const live = 1;\n"),
            ("src/dead.ts", "export const dead = 1;\n"),
        ],
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/main.ts".to_string(),
            to: "src/dead.ts".to_string(),
        },
    );

    assert!(result.paths.is_empty());
    assert_eq!(result.diagnostics.source_match_count, 1);
    assert_eq!(result.diagnostics.target_match_count, 1);
    assert_eq!(result.diagnostics.reachable_from_source_count, 3);
    assert_eq!(result.diagnostics.reachable_to_target_count, 2);
    assert_eq!(result.diagnostics.path_node_count, 0);
    assert_eq!(result.diagnostics.path_edge_count, 0);
}

#[test]
fn query_somepath_handles_circular_dependencies() {
    let result = query_inline_project(
        cycle_query_files(),
        QueryRequest {
            kind: QueryKind::Somepath,
            from: "src/root.ts".to_string(),
            to: "src/targets/sink.ts".to_string(),
        },
    );

    assert_eq!(result.paths.len(), 1);
    assert_eq!(
        result.paths[0]
            .nodes
            .iter()
            .map(query_node_label)
            .collect::<Vec<_>>(),
        vec![
            "src/root.ts",
            "src/cycle/a.ts:a",
            "src/cycle/a.ts",
            "src/cycle/b.ts:b",
            "src/cycle/b.ts",
            "src/targets/sink.ts:sink",
            "src/targets/sink.ts",
        ]
    );
    assert!(
        result.paths[0].edges.len() < 10,
        "somepath should terminate after a finite acyclic shortest path"
    );
}

#[test]
fn query_allpaths_handles_circular_dependencies() {
    let result = query_inline_project(
        cycle_query_files(),
        QueryRequest {
            kind: QueryKind::Allpaths,
            from: "src/root.ts".to_string(),
            to: "src/targets/sink.ts".to_string(),
        },
    );

    let graph = result.graph.expect("allpaths should return a graph");
    let node_labels = graph
        .nodes
        .iter()
        .map(query_node_label)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        node_labels,
        BTreeSet::from([
            "src/cycle/a.ts".to_string(),
            "src/cycle/a.ts:a".to_string(),
            "src/cycle/b.ts".to_string(),
            "src/cycle/b.ts:b".to_string(),
            "src/root.ts".to_string(),
            "src/targets/sink.ts".to_string(),
            "src/targets/sink.ts:sink".to_string(),
        ])
    );
    assert!(
        graph.edges.iter().any(|edge| {
            edge.from == "file:src/cycle/b.ts" && edge.to == "export:src/cycle/a.ts:a"
        }),
        "path subgraph should preserve the cycle edge when it is on a route to the target"
    );
    assert!(
        graph
            .nodes
            .iter()
            .all(|node| node.path != "src/targets/dead.ts"),
        "unreachable files should not be part of the path subgraph"
    );
    assert!(
        graph.edges.len() < 16,
        "cycle handling should produce a finite path subgraph"
    );
}

fn analyze_missing_import(mode: Option<&str>) -> Result<Analysis> {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();
    let mode_config = mode
        .map(|mode| format!(r#", "unresolvedImports": {{ "mode": "{mode}" }}"#))
        .unwrap_or_default();

    write_file(
        cwd,
        "codescythe.json",
        &format!(
            r#"{{
                  "entry": "src/main.ts",
                  "project": "src/**/*.ts"{mode_config}
                }}"#
        ),
    );
    write_file(cwd, "src/main.ts", "import './missing';\n");

    let config = crate::load_config(cwd, None).unwrap();
    analyze_path(cwd, &config, AnalysisOptions::default())
}

fn analyze_inline_project(files: &[(&str, &str)]) -> Analysis {
    analyze_inline_project_with_config(
        r#"{
              "entry": "src/entry.ts",
              "project": "src/**/*.ts"
            }"#,
        files,
    )
}

fn analyze_inline_project_with_config(config: &str, files: &[(&str, &str)]) -> Analysis {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();
    write_file(cwd, "codescythe.json", config);
    for (relative, contents) in files {
        write_file(cwd, relative, contents);
    }

    let config = crate::load_config(cwd, None).unwrap();
    analyze_path(cwd, &config, AnalysisOptions::default()).unwrap()
}

fn query_inline_project(files: &[(&str, &str)], request: QueryRequest) -> QueryResult {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();
    write_file(
        cwd,
        "codescythe.json",
        r#"{
              "entry": "src/main.ts",
              "project": "src/**/*.ts"
            }"#,
    );
    for (relative, contents) in files {
        write_file(cwd, relative, contents);
    }

    let config = crate::load_config(cwd, None).unwrap();
    query_path(cwd, &config, request).unwrap()
}

fn import_conflicts_inline_project(files: &[(&str, &str)]) -> ImportConflictResult {
    import_conflicts_inline_project_with_config(
        r#"{
          "entry": "src/main.ts",
          "project": "src/**/*.ts"
        }"#,
        files,
    )
}

fn import_conflicts_inline_project_with_config(
    config: &str,
    files: &[(&str, &str)],
) -> ImportConflictResult {
    let tempdir = tempfile::tempdir().unwrap();
    let cwd = tempdir.path();
    write_file(cwd, "codescythe.json", config);
    for (relative, contents) in files {
        write_file(cwd, relative, contents);
    }

    let config = crate::load_config(cwd, None).unwrap();
    query_import_conflicts(cwd, &config).unwrap()
}

fn cycle_query_files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "src/root.ts",
            "import { a } from './cycle/a';\nconsole.log(a);\n",
        ),
        (
            "src/cycle/a.ts",
            "import { b } from './b';\nexport const a = b;\n",
        ),
        (
            "src/cycle/b.ts",
            "import { a } from './a';\nimport { sink } from '../targets/sink';\nexport const b = a + sink;\n",
        ),
        ("src/targets/sink.ts", "export const sink = 1;\n"),
        ("src/targets/dead.ts", "export const dead = 1;\n"),
    ]
}

fn query_node_label(node: &QueryNode) -> String {
    if let Some(symbol) = &node.symbol {
        format!("{}:{symbol}", node.path)
    } else {
        node.path.clone()
    }
}

fn assert_no_unused_export(analysis: &Analysis, path: &str, name: &str) {
    assert!(
        !analysis
            .issues
            .exports
            .get(path)
            .is_some_and(|exports| exports.contains_key(name)),
        "expected {path}:{name} to be used, got {:?}",
        analysis.issues.exports.get(path)
    );
}

fn assert_unused_export(analysis: &Analysis, path: &str, name: &str) {
    assert!(
        analysis
            .issues
            .exports
            .get(path)
            .is_some_and(|exports| exports.contains_key(name)),
        "expected {path}:{name} to be unused, got {:?}",
        analysis.issues.exports.get(path)
    );
}

fn assert_unused_file(analysis: &Analysis, path: &str) {
    assert!(
        analysis.issues.files.contains_key(path),
        "expected {path} to be unused, got {:?}",
        analysis.issues.files
    );
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

fn fixture_path(name: &str) -> (tempfile::TempDir, PathBuf) {
    let relative = Path::new("tests/fixtures").join(name);
    let mut candidates = vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(&relative),
    ];

    if let Ok(test_srcdir) = env::var("TEST_SRCDIR") {
        let test_srcdir = PathBuf::from(test_srcdir);
        let workspace = env::var("TEST_WORKSPACE").unwrap_or_else(|_| "_main".to_string());
        candidates.push(test_srcdir.join(workspace).join(&relative));
        candidates.push(test_srcdir.join("_main").join(&relative));
    }

    if let Ok(current_dir) = env::current_dir() {
        candidates.push(current_dir.join(&relative));
    }

    for candidate in &candidates {
        if candidate.exists() {
            let tempdir = tempfile::tempdir().unwrap();
            let target = tempdir.path().join(name);
            copy_fixture(candidate, &target);
            return (tempdir, target);
        }
    }

    panic!(
        "failed to locate fixture {name}; tried: {}",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
}

fn copy_fixture(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in WalkDir::new(source).follow_links(true) {
        let entry = entry.unwrap();
        let relative = entry.path().strip_prefix(source).unwrap();
        let output = target.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&output).unwrap();
        } else if entry.file_type().is_file() {
            fs::copy(entry.path(), output).unwrap();
        }
    }
}
