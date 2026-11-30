use crate::utils;
use anyhow::Context;
use regex::Regex;
use std::{fs, sync::LazyLock};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::*;

static METADATA_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)\A\s*\/\/ ==UserScript==.*?\/\/ ==\/UserScript=="#).unwrap());
static IIFE_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)^\s*(?:['"]use strict['"];?\s*)?\(.*\)\s*\(\s*\)\s*;?\s*$"#).unwrap());

// TODO: everything
fn parse_metadata(content: &mut String) {
    if let Some(metadata_block) = METADATA_REGEX.find(content) {
        let metadata = metadata_block.as_str();
        if !metadata.contains("// @run-at document-start") {
            *content = format!("document.addEventListener('DOMContentLoaded', function() {{\n{}\n}});", content);
        }
    }
}

fn parse(mut content: String) -> String {
    if METADATA_REGEX.is_match(&content) {
        parse_metadata(&mut content);
    }

    // wrap it in an IIFE if it's not already
    if IIFE_REGEX.is_match(content.as_str()) {
        return content;
    }

    format!("(function() {{\n{}\n}})();", content)
}

pub fn load(webview: &ICoreWebView2, social: bool) -> anyhow::Result<()> {
    let mut scripts_dir = utils::settings_dir()?.join("scripts");
    if social {
        scripts_dir.push("social");
    }

    if let Ok(entries) = fs::read_dir(&scripts_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("js")) {
                continue;
            }

            let content = fs::read_to_string(&path).with_context(|| format!("failed to read userscript {}", path.display()))?;
            let parsed = parse(content);

            unsafe {
                webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(utils::create_utf_string(parsed).as_ptr()), None)?;
            }
        }
    }

    Ok(())
}
