use crate::usage::Provider;
use gpui::{IntoElement, Styled, px, rgb, svg};

pub const REFRESH:&[u8]=br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M20 10a8.2 8.2 0 1 0-.7 6M20 4v6h-6"/></svg>"#;
pub const RIGHT:&[u8]=br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M9 5l7 7-7 7" fill="none" stroke="black" stroke-width="2"/></svg>"#;
pub const DOWN:&[u8]=br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M5 9l7 7 7-7" fill="none" stroke="black" stroke-width="2"/></svg>"#;
pub const BRAND:&[u8]=br#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><path stroke="black" stroke-width="6" stroke-linecap="round" d="M6 25v-7M16 25V12M26 25V6"/></svg>"#;

pub fn mark(provider: Provider) -> impl IntoElement {
    let (color,path): (u32,&'static [u8])=match provider {
        Provider::Codex=>(0x91c1ff,br#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><g fill="none" stroke="black" stroke-width="2.6" stroke-linejoin="round" stroke-linecap="round"><path d="M21 27H10C-1 27 0 12 7 12 10 0 26 3 26 14 34 17 30 27 21 27Z"/><path d="m11 14 4 4-4 4m7 0h4"/></g></svg>"#),
        Provider::Claude=>(0xff9971,br#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><path fill="black" d="m14 1 3 1-1 11 5-11 3 2-6 10 10-8 2 3-10 6 11-2v3l-11 1 11 4-2 3-10-6 7 11-4 1-5-10 1 11h-4l1-11-6 10-3-2 7-10-11 8-1-4 11-5-11 2v-4h11L1 11l2-3 10 6L6 4l3-2 6 11Z"/></svg>"#),
        Provider::Copilot=>(0xc5acff,br#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><g stroke="black" stroke-width="2.4" fill="none" stroke-linejoin="round" stroke-linecap="round"><path d="M5 12c0-11 22-11 22 0v12q-11 8-22 0zM5 14l-3 3v6l3 1m22-10 3 3v6l-3 1M6 8q5-2 10 1 5-3 10-1M5 12q2 6 9 2l2-5 2 5q7 4 9-2M12 19v3m8-3v3"/></g></svg>"#),
        Provider::Antigravity=>(0x68dbcf,br#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><path d="M1 26C9 26 10 5 16 5s7 21 15 21c-9 4-11-10-15-10S10 30 1 26Z"/></svg>"#),
    };
    svg().data(path).size(px(32.)).text_color(rgb(color))
}
