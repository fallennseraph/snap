// tooltip

// A small label below and right of the mouse saying what's under it, with its keybind dimmed after it: black with a
// faint white border, like the settings menu. Near the screen's edges it's held inside the screen rather than moved to
// the mouse's other side. A change of text crossfades quickly, the old one fading out as the new one fades in. Each
// version is laid out once, when it appears.

use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
	D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout};
use windows::core::Result;
use windows_numerics::Vector2;

use crate::anim::{Tween, cubic_out};
use crate::gpu::{Paint, text_format, text_layout};
use crate::keys::Chord;
use crate::selection::Point;

// Sizes in pixels at 100% display scaling.
const FONT_SIZE: f32 = 12.0;
const PADDING_X: f32 = 6.0;
const PADDING_Y: f32 = 3.0;
const KEY_GAP: f32 = 6.0; // between the text and its keybind
const RADIUS: f32 = 4.0;
const OFFSET_X: f32 = 14.0; // from the mouse, clearing the arrow cursor
const OFFSET_Y: f32 = 20.0;

const BACKGROUND_OPACITY: f32 = 0.9;
const BORDER_OPACITY: f32 = 0.2;
const TEXT_OPACITY: f32 = 0.9;
const KEY_OPACITY: f32 = 0.5;
const FADE: Duration = Duration::from_millis(100);

// What a tooltip says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Content {
	pub text: &'static str,
	pub key: Chord, // `Chord::NONE` for none
}

struct Version {
	content: Content,
	text: IDWriteTextLayout,
	key: Option<(IDWriteTextLayout, f32)>, // with its left edge, from the tooltip's
	width: f32,
	height: f32,
	fade: Tween,
}

pub struct Tooltip {
	format: IDWriteTextFormat,
	scale: f32,
	fade: Duration,
	versions: Vec<Version>, // the last one is the current one, unless it's fading out too
}

impl Tooltip {
	// Fades in and out unless `animate` is false.
	pub fn new(write: &IDWriteFactory, scale: f32, animate: bool) -> Result<Self> {
		Ok(Self {
			format: text_format(write, (FONT_SIZE * scale).round())?,
			scale,
			fade: if animate { FADE } else { Duration::ZERO },
			versions: Vec::new(),
		})
	}

	// Shows `content`, or nothing, crossfading from what it showed before.
	pub fn update(&mut self, write: &IDWriteFactory, content: Option<Content>, now: Instant) -> Result<()> {
		self.versions
			.retain(|version| version.fade.target() > 0.0 || !version.fade.is_done(now));
		let current = (self.versions.last()).filter(|version| version.fade.target() > 0.0);
		if current.map(|version| version.content) == content {
			return Ok(());
		}
		for version in &mut self.versions {
			version.fade.retarget(0.0, now);
		}
		let Some(content) = content else {
			return Ok(());
		};
		let s = |size: f32| (size * self.scale).round();
		let (text, text_width, text_height) = text_layout(write, &self.format, content.text)?;
		let mut width = text_width.ceil();
		let key = if content.key.is_none() {
			None
		} else {
			let (key, key_width, _) = text_layout(write, &self.format, &content.key.to_string())?;
			let left = s(PADDING_X) + width + s(KEY_GAP);
			width += s(KEY_GAP) + key_width.ceil();
			Some((key, left))
		};
		let mut fade = Tween::new(0.0, self.fade, cubic_out);
		fade.retarget(1.0, now);
		self.versions.push(Version {
			content,
			text,
			key,
			width: width + 2.0 * s(PADDING_X),
			height: text_height.ceil() + 2.0 * s(PADDING_Y),
			fade,
		});
		Ok(())
	}

	// Whether anything shows (or is fading out), so it should follow the mouse.
	pub fn is_shown(&self) -> bool {
		!self.versions.is_empty()
	}

	pub fn is_animating(&self, now: Instant) -> bool {
		self.versions.iter().any(|version| !version.fade.is_done(now))
	}

	// Draws it by `mouse` on a `width` × `height` screen at `opacity`. Leaves per-primitive antialiasing on and the
	// brushes at full opacity.
	pub fn draw(
		&self,
		render_target: &ID2D1RenderTarget,
		paint: &Paint,
		mouse: Point,
		(width, height): (i32, i32),
		opacity: f32,
		now: Instant,
	) {
		let s = |size: f32| (size * self.scale).round();
		let line = self.scale.round().max(1.0);
		unsafe { render_target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
		for version in &self.versions {
			let opacity = opacity * version.fade.value(now);
			if opacity <= 0.0 {
				continue;
			}
			// held inside the screen, even if that puts it over the mouse
			let left = (mouse.x as f32 + s(OFFSET_X))
				.min(width as f32 - version.width)
				.max(0.0);
			let top = (mouse.y as f32 + s(OFFSET_Y))
				.min(height as f32 - version.height)
				.max(0.0);
			let rect = D2D_RECT_F {
				left,
				top,
				right: left + version.width,
				bottom: top + version.height,
			};
			let rounded = |inset: f32| D2D1_ROUNDED_RECT {
				rect: D2D_RECT_F {
					left: rect.left + inset,
					top: rect.top + inset,
					right: rect.right - inset,
					bottom: rect.bottom - inset,
				},
				radiusX: s(RADIUS),
				radiusY: s(RADIUS),
			};
			let text_top = top + s(PADDING_Y);
			// drawn solid and faded as one, so the border doesn't double up over the black
			paint.with_opacity(render_target, rect, opacity, || unsafe {
				paint.black.SetOpacity(BACKGROUND_OPACITY);
				render_target.FillRoundedRectangle(&rounded(0.0), &paint.black);
				paint.white.SetOpacity(BORDER_OPACITY);
				render_target.DrawRoundedRectangle(&rounded(line / 2.0), &paint.white, line, None);
				paint.white.SetOpacity(TEXT_OPACITY);
				let origin = Vector2 {
					X: left + s(PADDING_X),
					Y: text_top,
				};
				render_target.DrawTextLayout(origin, &version.text, &paint.white, D2D1_DRAW_TEXT_OPTIONS_NONE);
				if let Some((key, key_left)) = &version.key {
					paint.white.SetOpacity(KEY_OPACITY);
					let origin = Vector2 {
						X: left + key_left,
						Y: text_top,
					};
					render_target.DrawTextLayout(origin, key, &paint.white, D2D1_DRAW_TEXT_OPTIONS_NONE);
				}
			});
		}
		unsafe {
			paint.white.SetOpacity(1.0);
			paint.black.SetOpacity(1.0);
		}
	}
}
