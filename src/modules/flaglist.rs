use crate::{constants, utils};

const EXAMPLE_FLAGS: &str = r#"{
    "flags": [
        "--disable-gpu-vsync"
    ],
    "disabled_defaults": [
        ""
    ]
}"#;

pub fn load() -> anyhow::Result<String> {
    Ok(utils::load_filtered_list("user_flags.json", constants::DEFAULT_FLAGS, EXAMPLE_FLAGS)?.join(" "))
}
