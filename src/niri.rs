//! Canonical KDL for the shell-managed niri include.
use crate::{
    export::{HEADER, hex},
    palette,
};

pub fn render(primary: [u8; 3]) -> String {
    let active = hex(primary);
    let [r, g, b, _] = palette::EDGE.into_rgba8();
    let inactive = hex([r, g, b]);
    let colors =
        format!("        active-color \"{active}\"\n        inactive-color \"{inactive}\"");
    format!(
        "{HEADER}layout {{\n    focus-ring {{\n{colors}\n    }}\n    border {{\n{colors}\n    }}\n}}\n"
    )
}

pub fn managed(content: &str) -> bool {
    let Some((_, tail)) = content.split_once("active-color \"#") else {
        return false;
    };
    let Some(value) = tail
        .get(..6)
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
    else {
        return false;
    };
    let [_, r, g, b] = value.to_be_bytes();
    render([r, g, b]) == content
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_exact_dynamic_fragments_are_recognized() {
        let generated = super::render([135, 182, 193]);
        assert!(super::managed(&generated));
        assert!(!super::managed(
            &generated.replacen("#87B6C1", "#87B6C2", 1)
        ));
        assert!(!super::managed(&generated.to_lowercase()));
        assert!(!super::managed("active-color \"#123"));
    }
}
