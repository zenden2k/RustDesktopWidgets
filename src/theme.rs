use crate::{Palette, config::Theme};
use slint::Color;
fn color(hex: u32) -> Color {
    Color::from_rgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub fn palette(theme: Theme) -> Palette {
    let colors = match theme {
        Theme::Dark => [
            0x171a20, 0x20242c, 0x272d36, 0x363e4b, 0xf0f3f8, 0xa2adbf, 0x8ab8ff, 0x5ed9bb,
            0x353e4b,
        ],
        Theme::Light => [
            0xf1f4f9, 0xfafcff, 0xe9eef5, 0xd5dce7, 0x182338, 0x526074, 0x236cca, 0x087e74,
            0xdce5f1,
        ],
        Theme::Ocean => [
            0x0d202a, 0x102d3a, 0x173b49, 0x285365, 0xe4f6f7, 0x9abdc5, 0x57d6d1, 0x72aef8,
            0x244d5b,
        ],
        Theme::Lavender => [
            0x272133, 0x332b46, 0x403551, 0x55466d, 0xf4eeff, 0xbfb1d3, 0xc2a9fa, 0xfba2bc,
            0x504361,
        ],
    }
    .map(color);
    Palette {
        background: colors[0],
        panel: colors[1],
        card: colors[2],
        border: colors[3],
        text: colors[4],
        muted: colors[5],
        accent: colors[6],
        secondary: colors[7],
        track: colors[8],
        scrollbar_thumb: if theme == Theme::Light {
            color(0x768397)
        } else {
            colors[5]
        },
    }
}
