//! `isard api`: the public API's declarations (`crates/engine/src/public`, their `cfg_attr(isard_api, api(…))`
//! attributes) and the engine's calls they name (`crates/renderers/wgpu`, its `#[wasm_bindgen(js_name = …)]` methods
//! of `Engine`) read into `crates/engine/data/api.json`: what `scripts/build/api.ts` writes the TypeScript and the
//! Python from. `--check` fails if the file is not the one the sources make (the lint).
//!
//!   isard api [--check]

use crate::Args;
use quote::ToTokens;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, ImplItem, Item, Lit, Meta, Token};

/// The declarations, the engine's sources, the file written: from the repository's root
const DECLARED: &str = "crates/engine/src/public";
const ENGINE: &str = "crates/renderers/wgpu/src";
const OUT: &str = "crates/engine/data/api.json";

/// The attributes' keys naming an engine call
const ENGINE_KEYS: [&str; 3] = ["engine_add", "engine_set", "engine"];

pub fn run(args: &Args) -> Result<String, String> {
    let root = root()?;
    let mut items = Vec::new();

    for path in rust_files(&root.join(DECLARED))? {
        let file = parse(&path)?;

        items.extend(file.items.iter().filter_map(declared));
    }

    let named = engine_names(&items);
    let mut engine = Map::new();

    for path in rust_files(&root.join(ENGINE))? {
        for (name, method) in engine_methods(&parse(&path)?, &named) {
            engine.insert(name, method);
        }
    }
    if let Some(missing) = named.iter().find(|name| !engine.contains_key(*name)) {
        return Err(format!(
            "the declarations name the engine's `{missing}`, which it does not have"
        ));
    }

    let api = json!({
        "$comment": "Made by `isard api` from crates/engine/src/public and the engine's methods they name: not to edit",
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
    fs::create_dir_all(out.parent().unwrap_or(&root)).map_err(|e| e.to_string())?;
    fs::write(&out, text).map_err(|e| e.to_string())?;

    Ok(format!(
        "{OUT}: {} declarations, {} engine calls",
        items.len(),
        engine.len()
    ))
}

/// The repository's root: the nearest folder above with `crates/engine`
fn root() -> Result<PathBuf, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;

    here.ancestors()
        .find(|dir| dir.join("crates/engine").is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| "not in isard's repository".into())
}

/// The `.rs` files under a folder, in a stable order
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
            files.extend(rust_files(&path)?);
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

/// The engine's calls the declarations name
fn engine_names(items: &[Value]) -> BTreeSet<String> {
    let attrs = items.iter().flat_map(|item| {
        let fields = item["fields"].as_array().into_iter().flatten().map(|f| &f["api"]);

        std::iter::once(&item["api"]).chain(fields).collect::<Vec<_>>()
    });

    attrs
        .flat_map(|api| {
            ENGINE_KEYS
                .iter()
                .filter_map(|key| api[*key].as_str().map(str::to_owned))
        })
        .collect()
}

/// The methods of `impl Engine` blocks exported to JavaScript under one of `names`: their parameters (name, type)
fn engine_methods(file: &syn::File, names: &BTreeSet<String>) -> Vec<(String, Value)> {
    let blocks = file.items.iter().filter_map(|item| match item {
        Item::Impl(block) if block.self_ty.to_token_stream().to_string() == "Engine" => Some(block),
        _ => None,
    });

    blocks
        .flat_map(|block| &block.items)
        .filter_map(|item| {
            let ImplItem::Fn(method) = item else { return None };
            let name = js_name(&method.attrs)?;

            if !names.contains(&name) {
                return None;
            }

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
    fn reads_the_engine_calls_named_only() {
        let file: syn::File = syn::parse_str(
            "impl Engine {
                /// Circles
                #[wasm_bindgen(js_name = addCircles)]
                pub fn add_circles(&mut self, points: &[f64], feature_count: usize) -> u32 { 0 }
                #[wasm_bindgen(js_name = other)]
                pub fn other(&mut self) {}
            }",
        )
        .unwrap();
        let methods = engine_methods(&file, &BTreeSet::from(["addCircles".to_owned()]));

        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].1["params"][0]["name"], "points");
        assert_eq!(methods[0].1["params"][1]["type"], "usize");
    }
}
