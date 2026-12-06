//! Translate resolved UI rectangles into ordered, clipped native draw batches.

use std::{collections::HashMap, ops::Range, sync::Arc};

use engine_core::{
	asset_catalog::AssetId,
	ui_document::{UiDocument, UiKind, UiRect, UiWidget},
};
use renderer::{
	WindowRenderer,
	ui::{ScreenCanvas, bitmap_font_pixels},
	vulkan::{ModelPushConstants, RenderObject, VulkanMaterial, VulkanMesh},
};

use super::{HitTarget, UiPresentation, WidgetPresentation};
use crate::assets::{AssetManager, ImageAsset};

const MAX_UI_QUADS: usize = 16_384;

#[derive(Clone, Debug, PartialEq)]
enum MaterialKey {
	White,
	Text,
	Image(AssetId),
}

#[derive(Clone, Debug, PartialEq)]
struct DrawBatch {
	range: Range<u32>,
	material: MaterialKey,
	tint: [f32; 4],
}

pub(super) struct VisualFrame {
	batches: Vec<DrawBatch>,
	clip: [f32; 4],
	text_scale: f32,
}

impl VisualFrame {
	fn new(text_scale: f32) -> Self {
		Self { batches: Vec::new(), clip: [0.0; 4], text_scale }
	}

	fn push(&mut self, material: MaterialKey, tint: [f32; 4], from: usize, to: usize) {
		if from == to {
			return;
		}
		let range = from as u32..to as u32;
		if let Some(last) = self.batches.last_mut()
			&& last.material == material
			&& last.tint == tint
		{
			last.range.end = range.end;
			return;
		}
		self.batches.push(DrawBatch {
			range,
			material,
			tint,
		});
	}

	fn solid(&mut self, canvas: &mut ScreenCanvas, rect: [f32; 4], tint: [f32; 4]) {
		self.quad(canvas, rect, MaterialKey::White, tint);
	}

	fn quad(
		&mut self,
		canvas: &mut ScreenCanvas,
		rect: [f32; 4],
		material: MaterialKey,
		tint: [f32; 4],
	) {
		let start = canvas.indices().len();
		self.clipped_quad(canvas, rect, [0., 0., 1., 1.], tint[3]);
		self.push(material, tint, start, canvas.indices().len());
	}

	fn clipped_quad(&self, canvas: &mut ScreenCanvas, rect: [f32; 4], uv: [f32; 4], opacity: f32) {
		let [x, y, w, h] = rect;
		let [cx, cy, cw, ch] = self.clip;
		let left = x.max(cx);
		let top = y.max(cy);
		let right = (x + w).min(cx + cw);
		let bottom = (y + h).min(cy + ch);
		if opacity <= 0.0 || right <= left || bottom <= top {
			return;
		}
		let [u0, v0, u1, v1] = uv;
		let u = |at: f32| u0 + (u1 - u0) * ((at - x) / w);
		let v = |at: f32| v0 + (v1 - v0) * ((at - y) / h);
		canvas.quad(
			[left, top, right - left, bottom - top],
			[u(left), v(top), u(right), v(bottom)],
			[1.; 3],
		);
	}

	fn text(&mut self, canvas: &mut ScreenCanvas, rect: [f32; 4], text: &str, tint: [f32; 4]) {
		let [x, y, width, height] = rect;
		let glyph_height = height.clamp(0.0, 18.0 * self.text_scale);
		let scale = glyph_height / 14.0;
		if scale <= 0.0 || tint[3] <= 0.0 {
			return;
		}
		let advance = 12.0 * scale;
		let start = canvas.indices().len();
		let max_columns = (width / advance).floor() as usize;
		for (row, line) in text
			.lines()
			.take((height / glyph_height).max(1.0) as usize)
			.enumerate()
		{
			let offset = if row == 0 && !text.contains('\n') {
				(height - glyph_height) * 0.5
			} else {
				row as f32 * glyph_height
			};
			for (column, ch) in line.chars().take(max_columns.min(256)).enumerate() {
				let code = if ch.is_ascii() && !ch.is_ascii_control() {
					ch as u8
				} else {
					b'?'
				};
				let u = f32::from(code % 16) * 8.0;
				let v = f32::from(code / 16) * 8.0;
				self.clipped_quad(
					canvas,
					[
						x + column as f32 * advance,
						y + offset,
						10.0 * scale,
						glyph_height,
					],
					[u / 128.0, v / 64.0, (u + 5.0) / 128.0, (v + 7.0) / 64.0],
					tint[3],
				);
			}
		}
		self.push(MaterialKey::Text, tint, start, canvas.indices().len());
	}

	fn crosshair(&mut self, canvas: &mut ScreenCanvas, [x, y, w, h]: [f32; 4], tint: [f32; 4]) {
		let stroke = (w.min(h) * 0.10).max(1.0).min(w.min(h));
		self.solid(canvas, [x, y + (h - stroke) * 0.5, w, stroke], tint);
		self.solid(
			canvas,
			[x + (w - stroke) * 0.5, y, stroke, (h - stroke) * 0.5],
			tint,
		);
		self.solid(
			canvas,
			[
				x + (w - stroke) * 0.5,
				y + (h + stroke) * 0.5,
				stroke,
				(h - stroke) * 0.5,
			],
			tint,
		);
	}
}

pub(super) struct DrawResources {
	mesh: VulkanMesh,
	white: VulkanMaterial,
	text: VulkanMaterial,
	images: HashMap<AssetId, VulkanMaterial>,
	frame: VisualFrame,
}

impl DrawResources {
	pub(super) fn new(renderer: &WindowRenderer) -> Result<Self, String> {
		let white = renderer
			.upload_rgba8(1, 1, &[255; 4])
			.map_err(|e| e.to_string())?;
		let text = renderer
			.upload_rgba8(128, 64, &bitmap_font_pixels())
			.map_err(|e| e.to_string())?;
		Ok(Self {
			mesh: renderer.create_dynamic_mesh(MAX_UI_QUADS * 4, MAX_UI_QUADS * 6)?,
			white: VulkanMaterial::new(Arc::new(white), true, [1.; 4]),
			text: VulkanMaterial::new(Arc::new(text), true, [1.; 4]),
			images: HashMap::new(),
			frame: VisualFrame::new(1.0),
		})
	}

	pub(super) fn prepare(
		&mut self,
		renderer: &WindowRenderer,
		assets: &mut AssetManager,
		canvas: ScreenCanvas,
		frame: VisualFrame,
		generation: u64,
	) -> Result<(), String> {
		for batch in &frame.batches {
			if let MaterialKey::Image(id) = &batch.material
				&& !self.images.contains_key(id)
			{
				let material = load_image(renderer, assets, id, generation)?;
				self.images.insert(id.clone(), material);
			}
		}
		if !frame.batches.is_empty() {
			renderer.write_dynamic_mesh(&mut self.mesh, canvas.vertices(), canvas.indices())?;
		}
		self.frame = frame;
		Ok(())
	}

	pub(super) fn clear_images(&mut self) {
		self.images.clear();
	}

	pub(super) fn objects(&self) -> impl Iterator<Item = RenderObject<'_>> {
		self.frame.batches.iter().filter_map(move |batch| {
			let material = match &batch.material {
				MaterialKey::White => &self.white,
				MaterialKey::Text => &self.text,
				MaterialKey::Image(id) => self.images.get(id)?,
			};
			RenderObject::new(&self.mesh, material, ModelPushConstants::identity())
				.screen_ui()
				.with_tint(batch.tint)
				.with_index_range(batch.range.clone())
		})
	}
}

pub(super) fn build_frame(
	document: &UiDocument,
	rectangles: &[UiRect],
	presentation: &UiPresentation,
	focus: Option<&str>,
	extent: [f32; 2],
	text_scale: f32,
) -> Result<(ScreenCanvas, VisualFrame, Vec<HitTarget>), String> {
	let widgets: HashMap<_, _> = document
		.widgets
		.iter()
		.map(|widget| (widget.id.as_str(), widget))
		.collect();
	let mut canvas = ScreenCanvas::new(extent);
	let mut frame = VisualFrame::new(text_scale);
	let mut targets = Vec::new();
	for rectangle in rectangles {
		let Some(widget) = widgets.get(rectangle.id.as_str()).copied() else {
			continue;
		};
		let mut current = Some(widget);
		let mut hidden = false;
		while let Some(ancestor) = current {
			if presentation
				.widgets
				.get(&ancestor.id)
				.and_then(|value| value.visible)
				== Some(false)
			{
				hidden = true;
				break;
			}
			current = ancestor
				.parent
				.as_deref()
				.and_then(|parent| widgets.get(parent).copied());
		}
		if hidden {
			continue;
		}
		let visual = presentation.widgets.get(&widget.id);
		frame.clip = rectangle.clip;
		if draw_widget(
			&mut canvas,
			&mut frame,
			widget,
			rectangle.rect,
			visual,
			focus == Some(widget.id.as_str()),
		) && let Some(action) = &widget.action
		{
			targets.push(HitTarget {
				id: widget.id.clone(),
				rect: rectangle.clip,
				action: *action,
			});
		}
		if canvas.vertices().len() > MAX_UI_QUADS * 4 {
			return Err("Game UI exceeds its drawable geometry limit".into());
		}
	}
	Ok((canvas, frame, targets))
}

fn draw_widget(
	canvas: &mut ScreenCanvas,
	frame: &mut VisualFrame,
	widget: &UiWidget,
	rect: [f32; 4],
	visual: Option<&WidgetPresentation>,
	focused: bool,
) -> bool {
	let mut color = widget.color;
	if let Some(opacity) = visual.and_then(|visual| visual.opacity) {
		color[3] *= opacity.clamp(0.0, 1.0);
	}
	let text = visual
		.and_then(|visual| visual.text.as_deref())
		.unwrap_or(&widget.text);
	match widget.kind {
		UiKind::Crosshair | UiKind::Image => {
			if let Some(image) = &widget.image {
				frame.quad(canvas, rect, MaterialKey::Image(image.clone()), color);
			} else if widget.kind == UiKind::Crosshair {
				frame.crosshair(canvas, rect, color);
			}
		}
		UiKind::Panel => frame.solid(canvas, rect, color),
		UiKind::Label => frame.text(canvas, rect, text, color),
		UiKind::ProgressBar => {
			let value = visual
				.and_then(|visual| visual.value)
				.unwrap_or(widget.value)
				.clamp(0.0, 1.0);
			frame.solid(canvas, rect, [0.09, 0.10, 0.12, color[3]]);
			let mut fill = rect;
			fill[2] *= value;
			frame.solid(canvas, fill, color);
		}
		UiKind::Button => {
			if color[3] <= 0.0 {
				return false;
			}
			frame.solid(canvas, rect, color);
			if focused {
				let [x, y, w, h] = rect;
				let width = 2.0_f32.min(w * 0.5).min(h * 0.5);
				let outline = [1.0, 0.86, 0.50, color[3]];
				for border in [
					[x, y, w, width],
					[x, y + h - width, w, width],
					[x, y + width, width, h - 2.0 * width],
					[x + w - width, y + width, width, h - 2.0 * width],
				] {
					frame.solid(canvas, border, outline);
				}
			}
			let [x, y, w, h] = rect;
			frame.text(
				canvas,
				[x + 6., y, (w - 12.).max(0.), h],
				text,
				[1., 1., 1., color[3]],
			);
			return true;
		}
	}
	false
}

fn load_image(
	renderer: &WindowRenderer,
	assets: &mut AssetManager,
	id: &AssetId,
	generation: u64,
) -> Result<VulkanMaterial, String> {
	let cache_key = format!("game-ui:{generation}:{}", id.as_str());
	let texture = match assets.cached_image_texture(&cache_key) {
		Some(texture) => texture,
		None => {
			let (_, sprite) = bridge::particle_sprite::read_project(assets.root(), id)?;
			let image = ImageAsset::from_rgba8(sprite.width, sprite.height, sprite.rgba8)
				.map_err(|e| e.to_string())?;
			assets
				.load_image_texture(renderer, cache_key, &image)
				.map_err(|e| e.to_string())?
		}
	};
	Ok(VulkanMaterial::new(texture, true, [1.; 4]))
}

#[cfg(test)]
mod tests {
	use super::super::tests::FIXTURE;
	use super::*;

	#[test]
	fn panel_opacity_keeps_child_text_and_clipping_independent() {
		let mut document = UiDocument::from_json(FIXTURE).unwrap();
		let label = &mut document.widgets[2];
		label.kind = UiKind::Label;
		label.action = None;
		label.text = "HP".into();
		document.widgets.swap(1, 2);

		let layout = document.layout(100., 100.).unwrap();
		assert_eq!(layout[1].id, "panel");
		assert_eq!(layout[2].id, "button");
		assert_eq!(layout[2].clip, [20., 20., 10., 10.]);
		let mut presentation = UiPresentation::default();
		presentation.widgets.insert(
			"panel".into(),
			WidgetPresentation {
				opacity: Some(0.0),
				..Default::default()
			},
		);
		let (_, frame, _) =
			build_frame(&document, &layout, &presentation, None, [100.; 2], 1.0).unwrap();
		assert_eq!(frame.batches[1].material, MaterialKey::Text);
		assert_eq!(frame.batches[1].tint[3], 1.0);

		presentation.widgets.get_mut("panel").unwrap().visible = Some(false);
		let (_, frame, _) =
			build_frame(&document, &layout, &presentation, None, [100.; 2], 1.0).unwrap();
		assert!(
			frame
				.batches
				.iter()
				.all(|batch| batch.material != MaterialKey::Text)
		);
	}

	#[test]
	fn button_opacity_applies_to_label_and_focus_outline() {
		let mut document = UiDocument::from_json(FIXTURE).unwrap();
		let button = &mut document.widgets[2];
		button.color[3] = 0.4;
		button.text = "Retry".into();
		let layout = document.layout(100., 100.).unwrap();

		let (_, frame, targets) = build_frame(
			&document,
			&layout,
			&UiPresentation::default(),
			Some("button"),
			[100.; 2],
			1.0,
		)
		.unwrap();
		assert_eq!(targets.len(), 1);
		assert!(
			frame
				.batches
				.iter()
				.any(|batch| batch.tint == [1., 0.86, 0.5, 0.4])
		);
		assert!(
			frame
				.batches
				.iter()
				.any(|batch| batch.material == MaterialKey::Text && batch.tint[3] == 0.4)
		);

		document.widgets[2].color[3] = 0.0;
		let (_, frame, targets) = build_frame(
			&document,
			&layout,
			&UiPresentation::default(),
			Some("button"),
			[100.; 2],
			1.0,
		)
		.unwrap();
		assert!(targets.is_empty());
		assert!(
			frame
				.batches
				.iter()
				.all(|batch| batch.material != MaterialKey::Text)
		);
		assert!(
			frame
				.batches
				.iter()
				.all(|batch| batch.tint[..3] != [1., 0.86, 0.5])
		);
	}

	#[test]
	fn crosshair_is_passive_and_buttons_share_the_clipped_draw_rectangle() {
		let document = UiDocument::from_json(FIXTURE).unwrap();
		let layout = document.layout(100., 100.).unwrap();
		let (canvas, frame, targets) = build_frame(
			&document,
			&layout,
			&UiPresentation::default(),
			None,
			[100.; 2],
			1.0,
		)
		.unwrap();

		assert_eq!(frame.batches[0].tint[3], 0.5);
		assert_eq!(frame.batches[0].range, 0..18);
		let centerline = &canvas.vertices()[..4];
		assert!((centerline[0].position[0] + centerline[2].position[0]).abs() < 0.0001);
		assert!((centerline[0].position[1] + centerline[2].position[1]).abs() < 0.0001);
		assert_eq!(targets.len(), 1);
		assert_eq!(targets[0].id, "button");
		assert_eq!(targets[0].rect, [20., 20., 10., 10.]);
		assert!(targets[0].contains([25., 25.]));
		assert!(!targets[0].contains([35., 35.]));
	}

	#[test]
	fn large_text_uses_larger_glyphs_within_the_widget_clip() {
		let span = |scale| {
			let mut canvas = ScreenCanvas::new([100.0; 2]);
			let mut frame = VisualFrame::new(scale);
			frame.clip = [0.0, 0.0, 80.0, 40.0];
			frame.text(&mut canvas, [0.0, 0.0, 80.0, 40.0], "A", [1.0; 4]);
			let min = canvas.vertices().iter().map(|v| v.position[1]).fold(f32::INFINITY, f32::min);
			let max = canvas.vertices().iter().map(|v| v.position[1]).fold(f32::NEG_INFINITY, f32::max);
			max - min
		};
		assert!((span(1.5) / span(1.0) - 1.5).abs() < 1.0e-5);
	}
}
