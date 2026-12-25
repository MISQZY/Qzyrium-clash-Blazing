//! Shared form and control factories used across GPUI settings and page views.

mod chips;
mod parse;
mod rows;
mod select;
mod toggles;

pub use chips::{
    accent_chip, checkbox_chip, compact_checkbox_chip, mode_card, pill_choice_row,
    popover_menu_item,
};
pub use parse::{
    join_json_string_list, parse_optional_u64_field, parse_string_list, parse_u64_field,
};
pub use rows::{
    field_block, multiline_field, setting_input_row, setting_row, settings_input, warning_banner,
    warning_callout,
};
pub use select::{
    emoji_select, emoji_select_pairs, icon_select, plain_select, settings_select,
    settings_select_disabled, SelectConfig,
};
pub use toggles::{
    checkbox_toggle, disclosure_toggle, setting_toggle_row, toggle_pill, toggle_pill_disabled,
};
