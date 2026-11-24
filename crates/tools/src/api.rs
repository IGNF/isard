//! `isard api`: the public API's declarations (the structs and enums carrying a `cfg_attr(isard_api, api(…))`
//! attribute) and the engine's calls they name (the `#[wasm_bindgen(js_name = …)]` methods of the exported `Engine`),
//! wherever they are in the workspace, read into `scripts/build/api.json`: what `scripts/build/api.ts` writes the
//! TypeScript and the Python from. No crate nor folder is named here: the workspace's members come from
//! `cargo metadata`, every one of them is read, so code moved between crates or folders makes the same file.
//! `--check` fails if the file is not the one the sources make (the lint).
//!
//!   isard api [--check]

use crate::Args;
use quote::ToTokens;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, ImplItem, Item, Lit, Meta, Token};

/// The file written, from the workspace's root: beside the generator that reads it, outside any crate
const OUT: &str = "scripts/build/api.json";

/// The attributes' keys naming an engine call
const ENGINE_KEYS: [&str; 3] = ["engine_add", "engine_set", "engine"];

pub fn run(args: &Args) -> Result<String, String> {
    let (root, members) = workspace()?;
    let files: Vec<PathBuf> = members
        .iter()
        .map(|dir| rust_files(dir))
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    let mut items: BTreeMap<String, (Value, PathBuf)> = BTreeMap::new();
    let mut exported: BTreeMap<String, Vec<(Value, PathBuf)>> = BTreeMap::new();

    for path in &files {
        let file = parse(path)?;

        for item in declared_items(&file.items) {
            let name = item["name"].as_str().unwrap_or_default().to_owned();

            if let Some((_, first)) = items.get(&name) {
                return Err(format!(
                    "`{name}` is declared twice: {} and {}",
                    shown(&root, first),
                    shown(&root, path)
                ));
            }
            items.insert(name, (item, path.clone()));
        }
        for (name, method) in engine_methods(&file) {
            exported.entry(name).or_default().push((method, path.clone()));
        }
    }

    let items: Vec<Value> = items.into_values().map(|(item, _)| item).collect();
    let mut engine = Map::new();

    for (name, declared_by) in engine_names(&items) {
        match exported.remove(&name).unwrap_or_default().as_slice() {
            [] => {
                return Err(format!(
                    "`{declared_by}` names the engine's call `{name}`: no `#[wasm_bindgen(js_name = {name})]` method of \
                     an exported `Engine` in the workspace"
                ));
            }
            [(method, _)] => {
                engine.insert(name, method.clone());
            }
            found => {
                let places: Vec<String> = found.iter().map(|(_, path)| shown(&root, path)).collect();

                return Err(format!(
                    "`{declared_by}` names the engine's call `{name}`, exported {} times: {}",
                    found.len(),
                    places.join(", ")
                ));
            }
        }
    }

    let api = json!({
        "$comment": "Made by `isard api` from the workspace's declarations and the engine's calls they name: not to edit",
        "items": items,
        "engine": engine,
    });
    let text = format!("{}\n", serde_json::to_string_pretty(&api).map_err(|e| e.to_string())?);
    let out = root.join(OUT);

    if args.flag("--check") {
        let current = fs::read_to_string(&out).unwrap_or_default();

        return if current == text {
            Ok(format!("{OUT}: as the declarations make it"))
        } else {
            Err(format!("{OUT} is not the one the declarations make: run `isard api`"))
        };
    }
    fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;

    Ok(format!(
        "{OUT}: {} declarations, {} engine calls",
        items.len(),
        engine.len()
    ))
}

/// A path as the messages show it: from the workspace's root
fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).display().to_string()
}

/// The workspace's root and its members' folders, as `cargo metadata` gives them (wherever the members are)
fn workspace() -> Result<(PathBuf, Vec<PathBuf>), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;

    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr)));
    }

    let metadata: Value = serde_json::from_slice(&output.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let root = PathBuf::from(
        metadata["workspace_root"]
            .as_str()
            .ok_or("cargo metadata: no workspace_root")?,
    );
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut dirs: Vec<PathBuf> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|package| package["id"].as_str().is_some_and(|id| members.contains(id)))
        .filter_map(|package| Some(Path::new(package["manifest_path"].as_str()?).parent()?.to_path_buf()))
        .collect();

    dirs.sort();

    Ok((root, dirs))
}

/// The `.rs` files under a member's folder, in a stable order: not under another package (a folder with its own
/// `Cargo.toml`), nor its build outputs
fn rust_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();

    entries.sort();
    for path in entries {
        if path.is_dir() {
            let skipped = path.join("Cargo.toml").is_file()
                || path
                    .file_name()
                    .is_some_and(|name| name == "target" || name == "node_modules");

            if !skipped {
                files.extend(rust_files(&path)?);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }

    Ok(files)
}

fn parse(path: &Path) -> Result<syn::File, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;

    syn::parse_file(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The declared items of a file or an inline module: those carrying an `isard_api` attribute
fn declared_items(items: &[Item]) -> Vec<Value> {
    items
        .iter()
        .flat_map(|item| match item {
            Item::Mod(module) => module
                .content
                .as_ref()
                .map(|(_, inner)| declared_items(inner))
                .unwrap_or_default(),
            _ => declared(item)
                .filter(|value| value["api"].as_object().is_some_and(|keys| !keys.is_empty()))
                .into_iter()
                .collect(),
        })
        .collect()
}

/// A declared struct or enum: its name, documentation, attribute, fields or variants
fn declared(item: &Item) -> Option<Value> {
    match item {
        Item::Struct(s) => {
            let fields: Vec<Value> = s
                .fields
                .iter()
                .filter_map(|field| {
                    Some(json!({
                        "name": field.ident.as_ref()?.to_string(),
                        "type": type_text(&field.ty),
                        "doc": doc(&field.attrs),
                        "api": api(&field.attrs),
                    }))
                })
                .collect();

            Some(json!({
                "kind": "struct",
                "name": s.ident.to_string(),
                "doc": doc(&s.attrs),
                "api": api(&s.attrs),
                "fields": fields,
            }))
        }
        Item::Enum(e) => {
            let variants: Vec<Value> = e
                .variants
                .iter()
                .map(|v| json!({ "name": v.ident.to_string(), "doc": doc(&v.attrs) }))
                .collect();

            Some(json!({
                "kind": "enum",
                "name": e.ident.to_string(),
                "doc": doc(&e.attrs),
                "api": api(&e.attrs),
                "variants": variants,
            }))
        }
        _ => None,
    }
}

/// A type as written, its tokens' spaces left out but after commas
fn type_text(ty: &syn::Type) -> String {
    ty.to_token_stream().to_string().replace(' ', "").replace(',', ", ")
}

/// The documentation's lines, joined
fn doc(attrs: &[Attribute]) -> String {
    let lines: Vec<String> = attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            Meta::NameValue(nv) => match &nv.value {
                Expr::Lit(lit) => match &lit.lit {
                    Lit::Str(s) => Some(s.value().strip_prefix(' ').unwrap_or(&s.value()).to_owned()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .collect();

    lines.join("\n")
}

/// The keys of an item's `cfg_attr(isard_api, api(…))`: a string, a number or a flag (true) each
fn api(attrs: &[Attribute]) -> Value {
    let mut keys = Map::new();

    for attr in attrs.iter().filter(|a| a.path().is_ident("cfg_attr")) {
        let Ok(parts) = attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
            continue;
        };
        let mut parts = parts.into_iter();

        if !parts.next().is_some_and(|cfg| cfg.path().is_ident("isard_api")) {
            continue;
        }
        for part in parts {
            let Meta::List(inner) = part else { continue };
            let Ok(entries) = inner.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
                continue;
            };

            for entry in entries {
                let key = entry.path().to_token_stream().to_string();
                let value = match &entry {
                    Meta::NameValue(nv) => match &nv.value {
                        Expr::Lit(lit) => match &lit.lit {
                            Lit::Str(s) => json!(s.value()),
                            Lit::Int(i) => i.base10_parse::<i64>().map_or(Value::Null, |n| json!(n)),
                            Lit::Bool(b) => json!(b.value),
                            _ => Value::Null,
                        },
                        _ => Value::Null,
                    },
                    _ => json!(true),
                };

                keys.insert(key, value);
            }
        }
    }

    Value::Object(keys)
}

/// The engine's calls the declarations name, each with the declaration naming it (the first)
fn engine_names(items: &[Value]) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();

    for item in items {
        let owner = item["name"].as_str().unwrap_or_default();
        let fields = item["fields"].as_array().into_iter().flatten().map(|f| &f["api"]);

        for api in std::iter::once(&item["api"]).chain(fields) {
            for key in ENGINE_KEYS {
                if let Some(call) = api[key].as_str() {
                    names.entry(call.to_owned()).or_insert_with(|| owner.to_owned());
                }
            }
        }
    }

    names
}

/// The methods of the `#[wasm_bindgen] impl Engine` blocks exported to JavaScript (`js_name`): their parameters (name,
/// type) and documentation, by their JavaScript name
fn engine_methods(file: &syn::File) -> Vec<(String, Value)> {
    let blocks = file.items.iter().filter_map(|item| match item {
        Item::Impl(block)
            if block.self_ty.to_token_stream().to_string() == "Engine"
                && block.attrs.iter().any(|a| a.path().is_ident("wasm_bindgen")) =>
        {
            Some(block)
        }
        _ => None,
    });

    blocks
        .flat_map(|block| &block.items)
        .filter_map(|item| {
            let ImplItem::Fn(method) = item else { return None };
            let name = js_name(&method.attrs)?;
            let params: Vec<Value> = method
                .sig
                .inputs
                .iter()
                .filter_map(|input| match input {
                    syn::FnArg::Typed(t) => Some(json!({
                        "name": t.pat.to_token_stream().to_string(),
                        "type": type_text(&t.ty),
                    })),
                    syn::FnArg::Receiver(_) => None,
                })
                .collect();

            Some((name, json!({ "doc": doc(&method.attrs), "params": params })))
        })
        .collect()
}

/// A method's `#[wasm_bindgen(js_name = …)]`
fn js_name(attrs: &[Attribute]) -> Option<String> {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("wasm_bindgen"))
        .find_map(|attr| {
            let entries = attr
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .ok()?;

            entries.into_iter().find_map(|entry| match entry {
                Meta::NameValue(nv) if nv.path.is_ident("js_name") => Some(nv.value.to_token_stream().to_string()),
                _ => None,
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_declaration_and_its_inert_attributes() {
        let file: syn::File = syn::parse_str(
            r#"
            /// Discs
            #[cfg_attr(isard_api, api(method = "addCircles", rows = "points"))]
            pub struct CircleOptions {
                /// Its color
                #[cfg_attr(isard_api, api(default = "'#000'", slot = 0, option))]
                pub color: Styled<Color>,
            }
            "#,
        )
        .unwrap();
        let item = declared(&file.items[0]).unwrap();

        assert_eq!(item["doc"], "Discs");
        assert_eq!(item["api"]["method"], "addCircles");
        assert_eq!(item["fields"][0]["type"], "Styled<Color>");
        assert_eq!(item["fields"][0]["api"]["default"], "'#000'");
        assert_eq!(item["fields"][0]["api"]["slot"], 0);
        assert_eq!(item["fields"][0]["api"]["option"], true);
    }

    #[test]
    fn reads_the_exported_engine_calls() {
        let file: syn::File = syn::parse_str(
            "#[wasm_bindgen]
            impl Engine {
                /// Circles
                #[wasm_bindgen(js_name = addCircles)]
                pub fn add_circles(&mut self, points: &[f64], feature_count: usize) -> u32 { 0 }
                #[wasm_bindgen(js_name = other)]
                pub fn other(&mut self) {}
            }",
        )
        .unwrap();
        let methods = engine_methods(&file);

        assert_eq!(methods.len(), 2);
        assert_eq!(methods[0].0, "addCircles");
        assert_eq!(methods[0].1["params"][0]["name"], "points");
        assert_eq!(methods[0].1["params"][1]["type"], "usize");
    }
}
