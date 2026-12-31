//! The structural gates: the pure core keeps its boundary, and every crate keeps its place.

use crate::{fs, portable};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use syn::visit::Visit;

/// The crate that holds every pure decision.
pub const CORE: &str = "crates/sivi-core";

/// The first module that defined a protocol step, which the Quint model and its trace replay own; every other such module is a protocol owner of the assurance manifest.
pub const BINDER: &str = "crates/sivi-core/src/binder.rs";
/// The assurance manifest, whose protocol owners may define a step.
const ASSURE: &str = "assure.toml";
/// The shape of an owner that holds a protocol step.
const PROTOCOL: &str = "protocol";

/// The lints the core's root denies in its own `#![deny(...)]`, beyond the workspace policy.
pub const DENIED: [&str; 10] = [
    "clippy::unwrap_used",
    "clippy::expect_used",
    "clippy::panic",
    "clippy::todo",
    "clippy::unimplemented",
    "clippy::unreachable",
    "clippy::indexing_slicing",
    "clippy::string_slice",
    "clippy::exit",
    "clippy::mem_forget",
];

/// The workspace members and the members each may depend on.
pub const EDGES: [(&str, &[&str]); 6] = [
    ("sivi-core", &[]),
    ("sivi-markdown", &["sivi-core"]),
    ("sivi-theme", &["sivi-core"]),
    ("sivi-typst", &["sivi-core"]),
    (
        "sivi",
        &["sivi-core", "sivi-markdown", "sivi-theme", "sivi-typst"],
    ),
    ("xtask", &["sivi-core", "sivi-markdown", "sivi-theme"]),
];

const DEPENDENCY_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// The harnesses a rule module holds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Harnesses {
    /// The proofs, which must pass.
    pub proofs: Vec<String>,
    /// Fixed examples that still carry `#[kani::proof]`.
    pub probes: Vec<String>,
    /// Whether an enabled unit test checks a fixed input.
    pub has_example: bool,
}

#[derive(Default)]
struct StdUse {
    lines: Vec<usize>,
}

impl Visit<'_> for StdUse {
    fn visit_item_extern_crate(&mut self, item: &syn::ItemExternCrate) {
        if item.ident == "std" {
            self.lines.push(item.ident.span().start().line);
        }
        syn::visit::visit_item_extern_crate(self, item);
    }

    fn visit_path(&mut self, path: &syn::Path) {
        if let Some(first) = path.segments.first()
            && first.ident == "std"
        {
            self.lines.push(first.ident.span().start().line);
        }
        syn::visit::visit_path(self, path);
    }
}

#[derive(Default)]
struct KaniHarnesses {
    found: Harnesses,
    excludes_tests: bool,
    /// The inline modules enclosing the current item, outermost first.
    modules: Vec<String>,
}

fn admits_tests(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().all(|attr| {
        !attr.path().is_ident("ignore")
            && !attr.path().is_ident("cfg_attr")
            && (!attr.path().is_ident("cfg")
                || attr.parse_args::<syn::Ident>().is_ok_and(|id| id == "test"))
    })
}

fn is_kani_proof(attribute: &syn::Attribute) -> bool {
    let segments: Vec<String> = attribute
        .path()
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    segments == ["kani", "proof"]
}

impl KaniHarnesses {
    fn qualified(&self, name: &str) -> String {
        let mut path = self.modules.clone();
        path.push(name.to_owned());
        path.join("::")
    }
}

impl Visit<'_> for KaniHarnesses {
    fn visit_item_mod(&mut self, item: &syn::ItemMod) {
        let outer = self.excludes_tests;
        self.excludes_tests |= !admits_tests(&item.attrs);
        self.modules.push(item.ident.to_string());
        syn::visit::visit_item_mod(self, item);
        self.modules.pop();
        self.excludes_tests = outer;
    }

    fn visit_item_fn(&mut self, item: &syn::ItemFn) {
        let name = item.sig.ident.to_string();
        if !self.excludes_tests
            && name.starts_with("rejects_")
            && item.attrs.iter().any(|attr| attr.path().is_ident("test"))
            && admits_tests(&item.attrs)
        {
            self.found.has_example = true;
        }
        if item.attrs.iter().any(is_kani_proof) {
            let qualified = self.qualified(&name);
            if name.starts_with("rejects_") {
                self.found.probes.push(qualified);
            } else {
                self.found.proofs.push(qualified);
            }
        }
        syn::visit::visit_item_fn(self, item);
    }
}

/// The lines of `source` that name the standard library.
///
/// # Errors
///
/// Returns an error when the source fails to parse.
pub fn std_lines(source: &str) -> Result<Vec<usize>> {
    let file = syn::parse_file(source).context("parse the Rust source")?;
    let mut uses = StdUse::default();
    uses.visit_file(&file);
    Ok(uses.lines)
}

/// The Kani harnesses `source` defines, split into proofs and rejecting probes, each qualified by the inline modules that hold it.
///
/// # Errors
///
/// Returns an error when the source fails to parse.
pub fn harnesses(source: &str) -> Result<Harnesses> {
    let file = syn::parse_file(source).context("parse the Rust source")?;
    let mut visitor = KaniHarnesses::default();
    visitor.visit_file(&file);
    Ok(visitor.found)
}

/// Whether a qualified harness name is a rejecting probe.
#[must_use]
pub fn is_probe(qualified: &str) -> bool {
    qualified
        .rsplit("::")
        .next()
        .is_some_and(|name| name.starts_with("rejects_"))
}

/// The lints a crate root's `#![deny(...)]` attributes name from [`DENIED`].
#[must_use]
pub fn denied(root: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    for attribute in root.split("#![deny(").skip(1) {
        let list = attribute.split(")]").next().unwrap_or_default();
        for lint in list.split(',').map(str::trim) {
            if let Some(name) = DENIED.iter().find(|name| **name == lint) {
                found.push(*name);
            }
        }
    }
    found
}

/// The dependencies a manifest names in every dependency table, including the per-target ones.
///
/// # Errors
///
/// Returns an error when the manifest fails to parse as TOML.
pub fn dependencies(manifest: &str) -> Result<Vec<String>> {
    let manifest: toml::Table = toml::from_str(manifest).context("parse the manifest")?;
    let mut names = Vec::new();
    collect_dependencies(&manifest, &mut names);
    for target in manifest
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::values)
        .filter_map(toml::Value::as_table)
    {
        collect_dependencies(target, &mut names);
    }
    Ok(names)
}

fn collect_dependencies(table: &toml::Table, names: &mut Vec<String>) {
    for kind in DEPENDENCY_TABLES {
        if let Some(entries) = table.get(kind).and_then(toml::Value::as_table) {
            names.extend(entries.keys().cloned());
        }
    }
}

/// The name a crate manifest declares.
///
/// # Errors
///
/// Returns an error when the manifest fails to parse or names no package.
pub fn package_name(manifest: &str) -> Result<String> {
    let manifest: toml::Table = toml::from_str(manifest).context("parse the manifest")?;
    manifest
        .get("package")
        .and_then(toml::Value::as_table)
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .context("the manifest names no package")
}

fn members(root: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for path in fs::entries(&root.join("crates"))? {
        if fs::is_directory(&path)? {
            found.push(path);
        }
    }
    found.push(root.join("xtask"));
    Ok(found)
}

#[derive(Default)]
struct Constructors {
    lines: Vec<usize>,
}

fn test_item(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && attr.parse_args::<syn::Ident>().is_ok_and(|id| id == "test"))
    })
}

impl Visit<'_> for Constructors {
    fn visit_item_mod(&mut self, module: &syn::ItemMod) {
        if !test_item(&module.attrs) {
            syn::visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_fn(&mut self, function: &syn::ItemFn) {
        if !test_item(&function.attrs) {
            syn::visit::visit_item_fn(self, function);
        }
    }

    fn visit_path(&mut self, path: &syn::Path) {
        let mut parts = path.segments.iter().rev();
        if let (Some(method), Some(ty)) = (parts.next(), parts.next())
            && method.ident == "new"
            && ty.ident == "Diagnostic"
        {
            self.lines.push(ty.ident.span().start().line);
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_expr_struct(&mut self, value: &syn::ExprStruct) {
        if let Some(ty) = value.path.segments.last()
            && ty.ident == "Diagnostic"
        {
            self.lines.push(ty.ident.span().start().line);
        }
        syn::visit::visit_expr_struct(self, value);
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        type Arguments = syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>;
        type Repeat = syn::punctuated::Punctuated<syn::Expr, syn::Token![;]>;
        if let Ok(expressions) = mac.parse_body_with(Arguments::parse_terminated) {
            for expression in expressions {
                self.visit_expr(&expression);
            }
        } else if let Ok(expressions) = mac.parse_body_with(Repeat::parse_terminated) {
            for expression in expressions {
                self.visit_expr(&expression);
            }
        }
    }
}

fn diagnostic_findings(root: &Path, findings: &mut Vec<String>) -> Result<()> {
    for path in fs::files_with_suffix(&root.join("crates/sivi/src"), ".rs")? {
        let mut constructors = Constructors::default();
        let file = syn::parse_file(&fs::read_to_string(&path)?)?;
        if !test_item(&file.attrs) {
            constructors.visit_file(&file);
        }
        for line in constructors.lines {
            findings.push(format!(
                "{}:{line}: construct diagnostics in the core",
                portable(path.strip_prefix(root)?)
            ));
        }
    }
    Ok(())
}

fn core_findings(root: &Path, findings: &mut Vec<String>) -> Result<()> {
    let core = root.join(CORE);
    let manifest = fs::read_to_string(&core.join("Cargo.toml"))?;
    let names = dependencies(&manifest)?;
    if !names.is_empty() {
        findings.push(format!(
            "{CORE} depends on {}; the core reaches no crate at all, so move the need behind a value an adapter passes in",
            names.join(", ")
        ));
    }
    let library = fs::read_to_string(&core.join("src/lib.rs"))?;
    if !library.lines().any(|line| line.trim() == "#![no_std]") {
        findings.push(format!("{CORE} must remain unconditionally no_std"));
    }
    let found = denied(&library);
    for lint in DENIED {
        if !found.contains(&lint) {
            findings.push(format!("{CORE} no longer denies {lint} in its crate root"));
        }
    }
    for path in fs::files_with_suffix(&core.join("src"), ".rs")? {
        let source = fs::read_to_string(&path)?;
        for line in std_lines(&source)? {
            findings.push(format!(
                "{}:{line}: the core cannot name std",
                portable(&path)
            ));
        }
    }
    Ok(())
}

fn rule_findings(root: &Path, findings: &mut Vec<String>) -> Result<()> {
    let core_source = root.join(CORE).join("src");
    let discovered = crate::proofs::discover(root)?;
    let manifest = crate::obligations::load(root)?;
    findings.extend(crate::proofs::declaration_findings(&discovered, &manifest));
    for member in members(root)? {
        let source = member.join("src");
        if source.starts_with(&core_source) {
            continue;
        }
        for path in fs::files_with_suffix(&source, "_rules.rs")? {
            findings.push(format!(
                "{}: a rule module lives in {CORE}, where its Kani harnesses own it",
                portable(&path)
            ));
        }
    }
    Ok(())
}

/// The modules that may define a protocol step: those `assure.toml` names as protocol owners, each with a Quint model and a trace replay, or the binder alone where no manifest exists.
fn protocol_owners(root: &Path) -> Result<Vec<PathBuf>> {
    let manifest = root.join(ASSURE);
    if !fs::is_file(&manifest)? {
        return Ok(vec![root.join(BINDER)]);
    }
    let table: toml::Table = fs::read_to_string(&manifest)?
        .parse()
        .with_context(|| format!("parse {ASSURE}"))?;
    Ok(table
        .get("owner")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|owner| owner.get("shape").and_then(toml::Value::as_str) == Some(PROTOCOL))
        .filter_map(|owner| owner.get("path").and_then(toml::Value::as_str))
        .map(|path| root.join(path))
        .collect())
}

fn step_findings(root: &Path, findings: &mut Vec<String>) -> Result<()> {
    let owners = protocol_owners(root)?;
    for member in members(root)? {
        for path in fs::files_with_suffix(&member.join("src"), ".rs")? {
            if owners.contains(&path) {
                continue;
            }
            let source = fs::read_to_string(&path)?;
            for (index, line) in source.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("pub fn step(") || trimmed.starts_with("pub const fn step(")
                {
                    findings.push(format!(
                        "{}:{}: a protocol step lives only in a module {ASSURE} names as a protocol owner, such as {BINDER}, whose Quint model and trace replay own it",
                        portable(&path),
                        index.saturating_add(1)
                    ));
                }
            }
        }
    }
    Ok(())
}

fn edge_findings(root: &Path, findings: &mut Vec<String>) -> Result<()> {
    let member_names: Vec<&str> = EDGES.iter().map(|(name, _)| *name).collect();
    for member in members(root)? {
        let manifest = fs::read_to_string(&member.join("Cargo.toml"))?;
        let name = package_name(&manifest)?;
        let Some((_, allowed)) = EDGES.iter().find(|(candidate, _)| *candidate == name) else {
            findings.push(format!(
                "{}: the crate {name} is not in the dependency map of xtask/src/structure.rs",
                portable(&member)
            ));
            continue;
        };
        for dependency in dependencies(&manifest)? {
            if member_names.contains(&dependency.as_str())
                && !allowed.contains(&dependency.as_str())
            {
                findings.push(format!(
                    "{name} depends on {dependency}, which the dependency direction forbids"
                ));
            }
        }
    }
    Ok(())
}

/// Every way the checkout breaks its structure.
///
/// # Errors
///
/// Returns an error when a manifest or source cannot be read or parsed.
pub fn findings(root: &Path) -> Result<Vec<String>> {
    let mut findings = Vec::new();
    core_findings(root, &mut findings)?;
    rule_findings(root, &mut findings)?;
    step_findings(root, &mut findings)?;
    edge_findings(root, &mut findings)?;
    diagnostic_findings(root, &mut findings)?;
    Ok(findings)
}

/// Refuses a checkout that breaks its structure, naming each breach.
///
/// # Errors
///
/// Returns an error listing every finding, or when the checkout cannot be read.
pub fn check(root: &Path) -> Result<()> {
    let found = findings(root)?;
    ensure!(
        found.is_empty(),
        "the checkout breaks its structure:\n{}",
        found.join("\n")
    );
    eprintln!("structure: the core keeps its boundary and every crate keeps its place");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{BINDER, CORE, DENIED, denied, dependencies, findings, harnesses, std_lines};
    use crate::fs;
    use std::path::Path;

    fn core_root() -> String {
        format!(
            "#![no_std]\n#![deny(\n    {}\n)]\nextern crate alloc;\n",
            DENIED.join(",\n    ")
        )
    }

    fn write_crate(root: &Path, name: &str, dependencies: &str, lib: &str) {
        let directory = if name == "xtask" {
            root.join("xtask")
        } else {
            root.join("crates").join(name)
        };
        fs::write(
            &directory.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n[dependencies]\n{dependencies}").as_bytes(),
        )
        .unwrap();
        fs::write(&directory.join("src/lib.rs"), lib.as_bytes()).unwrap();
    }

    fn clean_checkout(root: &Path) {
        write_crate(root, "sivi-core", "", &core_root());
        write_crate(
            root,
            "sivi-markdown",
            "sivi-core = { path = \"../sivi-core\" }\n",
            "",
        );
        write_crate(
            root,
            "sivi-theme",
            "sivi-core = { path = \"../sivi-core\" }\n",
            "",
        );
        write_crate(
            root,
            "sivi-typst",
            "sivi-core = { path = \"../sivi-core\" }\n",
            "",
        );
        write_crate(
            root,
            "sivi",
            "sivi-core = { path = \"../sivi-core\" }\n",
            "",
        );
        write_crate(root, "xtask", "", "");
    }

    #[test]
    fn the_deny_list_is_read_lint_by_lint() {
        assert_eq!(denied(&core_root()), DENIED.to_vec());
        let fewer = core_root().replace("clippy::indexing_slicing,", "");
        assert_eq!(denied(&fewer).len(), DENIED.len() - 1);
        assert_eq!(denied("#![allow(clippy::panic)]"), Vec::<&str>::new());
    }

    #[test]
    fn every_dependency_table_counts() {
        assert_eq!(
            dependencies("[package]\nname = \"sivi-core\"\n").unwrap(),
            Vec::<String>::new()
        );
        let names = dependencies(
            "[dependencies]\nserde = \"1\"\n[dev-dependencies]\nx = \"1\"\n[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n",
        )
        .unwrap();
        assert_eq!(names, ["serde", "x", "libc"]);
    }

    #[test]
    fn the_workspace_only_admits_the_kani_flag_for_conditional_checks() {
        let manifest: toml::Value = toml::from_str(include_str!("../../Cargo.toml")).unwrap();
        let mut policy = &manifest;
        for key in ["workspace", "lints", "rust", "unexpected_cfgs", "check-cfg"] {
            policy = policy.get(key).unwrap();
        }
        let flags: Vec<_> = policy
            .as_array()
            .unwrap()
            .iter()
            .map(|flag| flag.as_str().unwrap())
            .collect();
        assert_eq!(flags, ["cfg(kani)"]);
    }

    #[test]
    fn std_paths_and_harnesses_are_found_by_syntax() {
        assert_eq!(
            std_lines("extern crate alloc;\nfn f() { std::fs::read(\"x\"); }").unwrap(),
            [2]
        );
        assert_eq!(std_lines("\nextern crate std;").unwrap(), [2]);
        std_lines("fn broken(").unwrap_err();
        let found = harnesses(
            "#[cfg_attr(kani, allow(dead_code))]\nfn plain() {}\n#[cfg(kani)]\nmod proofs {\n#[kani::proof]\nfn fits() {}\n#[kani::proof]\nfn rejects_a_false_claim() {}\n#[test]\nfn other() {}\n}",
        )
        .unwrap();
        assert_eq!(found.proofs, ["proofs::fits"]);
        assert_eq!(found.probes, ["proofs::rejects_a_false_claim"]);
        assert!(super::is_probe("proofs::rejects_a_false_claim"));
        assert!(!super::is_probe("proofs::fits"));
    }

    #[test]
    fn the_shell_can_create_a_diagnostic_only_in_a_test() {
        let root = tempfile::tempdir().unwrap();
        clean_checkout(root.path());
        let baseline = findings(root.path()).unwrap();
        let path = root.path().join("crates/sivi/src/lib.rs");
        let fixtures = r#"
#[cfg(test)]
mod tests { fn example() { Diagnostic::new(code, reason); } }
#[test]
fn example() { Diagnostic::new(code, reason); }
fn check() {
    let text = "Diagnostic::new";
    Diagnostic::typst_warning(message, hints);
}
"#;
        fs::write(&path, fixtures.as_bytes()).unwrap();
        assert_eq!(findings(root.path()).unwrap(), baseline);
        let mut expected = baseline;
        expected.push(String::from(
            "crates/sivi/src/lib.rs:1: construct diagnostics in the core",
        ));
        for body in [
            "Diagnostic::new(code, reason)",
            "crate::diagnostic::Diagnostic::new(code, reason)",
            "vec![Diagnostic::new(code, reason)]",
            "vec![Diagnostic::new(code, reason); 2]",
            "Diagnostic { code, message, ..base }",
        ] {
            let source = format!("fn check() {{ {body}; }}");
            fs::write(&path, source.as_bytes()).unwrap();
            assert_eq!(findings(root.path()).unwrap(), expected, "{body}");
        }
    }

    #[test]
    fn the_terminal_leaves_the_verdict_and_severity_to_the_core() {
        use syn::visit::Visit;
        struct Decisions;
        impl Visit<'_> for Decisions {
            fn visit_path(&mut self, path: &syn::Path) {
                if let Some(ty) = path.segments.iter().rev().nth(1) {
                    assert!(ty.ident != "Verdict" && ty.ident != "Severity");
                }
                syn::visit::visit_path(self, path);
            }
        }
        let source = include_str!("../../crates/sivi/src/ui/app.rs");
        for item in syn::parse_file(source).unwrap().items {
            if !matches!(&item, syn::Item::Mod(module) if module.ident == "tests") {
                Decisions.visit_item(&item);
            }
        }
    }

    fn assert_bounded_loops(item: &syn::Item) {
        use syn::visit::Visit;

        #[derive(Default)]
        struct LoopCheck {
            open: bool,
        }

        impl Visit<'_> for LoopCheck {
            fn visit_expr(&mut self, node: &syn::Expr) {
                if matches!(node, syn::Expr::Loop(_) | syn::Expr::While(_)) {
                    self.open = true;
                }
                if let syn::Expr::ForLoop(repeat) = node
                    && !matches!(repeat.expr.as_ref(), syn::Expr::Range(range) if range.end.is_some())
                {
                    self.open = true;
                }
                syn::visit::visit_expr(self, node);
            }
        }

        for source in ["{ loop {} }", "{ while n > 0 {} }", "{ for _ in 0.. {} }"] {
            let mut rejected = LoopCheck::default();
            rejected.visit_block(&syn::parse_str(source).unwrap());
            assert!(rejected.open);
        }

        let mut check = LoopCheck::default();
        check.visit_item(item);
        assert!(!check.open);
    }

    #[test]
    fn point_formatting_uses_only_loops_with_an_explicit_end() {
        let source = include_str!("../../crates/sivi-core/src/length.rs");
        let file = syn::parse_file(source).unwrap();
        let formatter = file.items.iter().find(|item| {
            matches!(item, syn::Item::Impl(block)
                if matches!(block.self_ty.as_ref(), syn::Type::Path(ty) if ty.path.is_ident("Length"))
                    && block.items.iter().any(|member| matches!(member,
                        syn::ImplItem::Fn(f) if f.sig.ident == "fmt")))
        });
        assert_bounded_loops(formatter.unwrap());
    }

    #[test]
    fn scanning_slides_stops_after_a_bounded_number_of_lines() {
        let source = include_str!("../../crates/sivi-markdown/src/scanner.rs");
        let file = syn::parse_file(source).unwrap();
        let scan = file
            .items
            .iter()
            .find(|item| matches!(item, syn::Item::Fn(f) if f.sig.ident == "with_rejected"));
        assert_bounded_loops(scan.unwrap());
    }

    #[test]
    fn the_public_split_reads_a_slice_of_prepared_lengths() {
        let source = include_str!("../../crates/sivi-core/src/split_rules.rs");
        let file = syn::parse_file(source).unwrap();
        let input = file.items.iter().find_map(|item| {
            if let syn::Item::Fn(function) = item
                && function.sig.ident == "split_point"
                && function.sig.generics.params.is_empty()
                && let Some(syn::FnArg::Typed(input)) = function.sig.inputs.first()
                && let syn::Type::Path(ty) = input.ty.as_ref()
            {
                Some(&ty.path)
            } else {
                None
            }
        });
        let path = input.map(|path| {
            path.segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            path.as_deref(),
            Some(["core", "slice", "Iter"].map(String::from).as_slice())
        );
    }

    #[test]
    fn the_character_proof_keeps_the_string_writer_in_native_tests() {
        use syn::visit::Visit;

        struct SharedImports;

        impl Visit<'_> for SharedImports {
            fn visit_ident(&mut self, name: &syn::Ident) {
                assert_ne!(
                    name, "string_literal",
                    "only native tests write full strings"
                );
            }
        }

        let source = crate::root()
            .unwrap()
            .join(CORE)
            .join("src/escape_rules.rs");
        let file = syn::parse_file(&fs::read_to_string(&source).unwrap()).unwrap();
        let (_, proofs) = file
            .items
            .iter()
            .find_map(|item| {
                if let syn::Item::Mod(module) = item
                    && module.ident == "proofs"
                {
                    module.content.as_ref()
                } else {
                    None
                }
            })
            .unwrap();
        for item in proofs {
            if let syn::Item::Use(import) = item
                && !import.attrs.iter().any(|attr| {
                    attr.path().is_ident("cfg")
                        && attr.parse_args::<syn::Ident>().is_ok_and(|id| id == "test")
                })
            {
                SharedImports.visit_item_use(import);
            }
        }
    }

    #[test]
    fn the_structure_check_refuses_a_renamed_harness() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        clean_checkout(root);
        let module = root.join(CORE).join("src/count_rules.rs");
        let source = r"
#[kani::proof]
fn count_is_positive() { kani::cover!(true); assert!(1 > 0); }
#[cfg(test)]
mod tests {
    #[test]
    fn rejects_zero() { assert_ne!(0, 1); }
}
";
        let manifest = r#"
[[obligation]]
verifier = "kani"
source = "crates/sivi-core/src/count_rules.rs"
harnesses = [{ name = "count_is_positive", covers = 1, contract = "positive", input_domain = "one", bound = "complete" }]
"#;
        fs::write(&module, source.as_bytes()).unwrap();
        let path = root.join(crate::obligations::MANIFEST);
        fs::write(&path, manifest.as_bytes()).unwrap();
        assert_eq!(findings(root).unwrap(), Vec::<String>::new());
        for disabled in [
            source.replace("#[cfg(test)]", "#[cfg(kani)]"),
            source.replace("#[test]", "#[test] #[ignore]"),
            source.replace("#[test]", "#[test] #[cfg_attr(test, ignore)]"),
            source.replace("#[test]", "#[test] #[cfg(any())]"),
            source.replace("#[test]", ""),
            source.replace("rejects_zero", "accepts_one"),
        ] {
            fs::write(&module, disabled.as_bytes()).unwrap();
            let report = findings(root).unwrap().join("\n");
            assert!(report.contains("rejects_*"), "{report}");
        }
        let renamed = source.replace("count_is_positive", "count_exceeds_zero");
        fs::write(&module, renamed.as_bytes()).unwrap();
        let report = findings(root).unwrap().join("\n");
        for name in ["count_rules.rs", "count_is_positive", "count_exceeds_zero"] {
            assert!(report.contains(name));
        }
    }

    #[test]
    fn an_empty_inventory_cannot_pass_the_kani_check() {
        let root = tempfile::tempdir().unwrap();
        clean_checkout(root.path());
        assert_eq!(
            findings(root.path()).unwrap(),
            ["Kani needs at least one rule module"]
        );
    }

    #[test]
    fn each_breach_is_named() {
        let root = tempfile::tempdir().unwrap();
        clean_checkout(root.path());
        let core = root.path().join(CORE);
        fs::write(
            &core.join("Cargo.toml"),
            b"[package]\nname = \"sivi-core\"\n[dev-dependencies]\nserde = \"1\"\n",
        )
        .unwrap();
        fs::write(
            &core.join("src/lib.rs"),
            b"#![deny(clippy::unwrap_used)]\nfn f() { std::process::exit(1) }\n",
        )
        .unwrap();
        fs::write(&core.join("src/fit_rules.rs"), b"pub fn fit() {}\n").unwrap();
        fs::write(&root.path().join("crates/sivi/src/x_rules.rs"), b"").unwrap();
        fs::write(
            &root.path().join("crates/sivi/src/proto.rs"),
            b"pub fn step() {}\n",
        )
        .unwrap();
        fs::write(&root.path().join(BINDER), b"pub fn step() {}\n").unwrap();
        fs::write(
            &root.path().join("crates/sivi-theme/Cargo.toml"),
            b"[package]\nname = \"sivi-theme\"\n[dependencies]\nsivi-markdown = { path = \"../sivi-markdown\" }\n",
        )
        .unwrap();
        let text = findings(root.path()).unwrap().join("\n");
        assert!(text.contains("depends on serde"), "{text}");
        assert!(
            text.contains("must remain unconditionally no_std"),
            "{text}"
        );
        assert!(text.contains("no longer denies clippy::panic"), "{text}");
        assert!(
            text.contains("lib.rs:2: the core cannot name std"),
            "{text}"
        );
        assert!(
            text.contains("fit_rules.rs: a rule module proves"),
            "{text}"
        );
        assert!(text.contains("fit_rules.rs: a rule module shows"), "{text}");
        assert!(
            text.contains("x_rules.rs: a rule module lives in"),
            "{text}"
        );
        assert!(
            text.contains("proto.rs:1: a protocol step lives only in"),
            "{text}"
        );
        assert!(!text.contains("binder.rs:1"), "{text}");
        assert!(
            text.contains("sivi-theme depends on sivi-markdown"),
            "{text}"
        );
    }
}
