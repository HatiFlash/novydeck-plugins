use crate::api::{DailyForecast, ForecastDay, TempUnit, WeatherData};
use crate::wmo::{
    map_wmo, WeatherGlyph, ACCENT_AMBER, ACCENT_BLUE, ACCENT_RED, BG_BLACK, FG_GRAY, FG_WHITE,
};
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;

pub const SIZE: u32 = novydeck_sdk::SIZE;
const FONT: &[u8] = include_bytes!("../../novydeck-sdk/assets/DejaVuSans.ttf");

fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= SIZE as i32 || y >= SIZE as i32 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let px = img.get_pixel_mut(x as u32, y as u32);
    px[0] = (px[0] as f32 * (1.0 - a) + rgb[0] as f32 * a).round() as u8;
    px[1] = (px[1] as f32 * (1.0 - a) + rgb[1] as f32 * a).round() as u8;
    px[2] = (px[2] as f32 * (1.0 - a) + rgb[2] as f32 * a).round() as u8;
    px[3] = 255;
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).hypot(py - cy)) - r
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Signed distance to a clean rounded cloud silhouette centered at (cx, cy).
fn sd_cloud(px: f32, py: f32, cx: f32, cy: f32, s: f32) -> f32 {
    let x = (px - cx) / s;
    let y = (py - cy) / s;
    let left = sd_circle(x, y, -13.0, 3.0, 9.5);
    let top = sd_circle(x, y, -2.0, -5.0, 12.5);
    let right = sd_circle(x, y, 13.0, 3.5, 9.0);
    let base = sd_rounded_box(x, y, 0.0, 7.0, 13.5, 5.5, 4.5);
    left.min(top).min(right).min(base) * s
}

/// Signed distance to a crescent moon centered at (cx, cy).
fn sd_moon(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let outer = sd_circle(px, py, cx, cy, r);
    let cutout = sd_circle(px, py, cx + r * 0.52, cy - r * 0.36, r * 0.84);
    outer.max(-cutout)
}

fn paint_sdf(
    img: &mut RgbaImage,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    rgb: [u8; 3],
    sdf: impl Fn(f32, f32) -> f32,
) {
    let x0 = min_x.max(0);
    let x1 = max_x.min(SIZE as i32 - 1);
    let y0 = min_y.max(0);
    let y1 = max_y.min(SIZE as i32 - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5);
            let cov = (0.65 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(img, x, y, rgb, cov);
            }
        }
    }
}

fn draw_capsule(
    img: &mut RgbaImage,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    radius: f32,
    rgb: [u8; 3],
) {
    let pad = radius.ceil() as i32 + 2;
    let min_x = ax.min(bx).floor() as i32 - pad;
    let max_x = ax.max(bx).ceil() as i32 + pad;
    let min_y = ay.min(by).floor() as i32 - pad;
    let max_y = ay.max(by).ceil() as i32 + pad;
    paint_sdf(img, min_x, max_x, min_y, max_y, rgb, |x, y| {
        sd_segment(x, y, ax, ay, bx, by) - radius
    });
}

fn draw_sun(img: &mut RgbaImage, cx: f32, cy: f32, radius: f32, stroke: f32, rgb: [u8; 3]) {
    let half = stroke * 0.5;
    let ray_in = radius + stroke * 1.15;
    let ray_out = ray_in + radius * 0.48;
    let bound = (ray_out + stroke).ceil() as i32 + 2;
    paint_sdf(
        img,
        cx as i32 - bound,
        cx as i32 + bound,
        cy as i32 - bound,
        cy as i32 + bound,
        rgb,
        |x, y| sd_circle(x, y, cx, cy, radius).abs() - half,
    );
    for i in 0..8 {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
        let (s, c) = angle.sin_cos();
        draw_capsule(
            img,
            cx + c * ray_in,
            cy + s * ray_in,
            cx + c * ray_out,
            cy + s * ray_out,
            half,
            rgb,
        );
    }
}

fn draw_cloud_outline(
    img: &mut RgbaImage,
    cx: f32,
    cy: f32,
    scale: f32,
    stroke: f32,
    rgb: [u8; 3],
) {
    let half = stroke * 0.5;
    let rx = (28.0 * scale + stroke).ceil() as i32;
    let ry = (24.0 * scale + stroke).ceil() as i32;
    paint_sdf(
        img,
        cx as i32 - rx,
        cx as i32 + rx,
        cy as i32 - ry,
        cy as i32 + ry,
        rgb,
        |x, y| sd_cloud(x, y, cx, cy, scale).abs() - half,
    );
}

fn draw_glyph(img: &mut RgbaImage, glyph: WeatherGlyph, cx: f32, cy: f32) {
    let stroke = 4.2;
    let half = stroke * 0.5;
    match glyph {
        WeatherGlyph::ClearDay => {
            draw_sun(img, cx, cy, 11.5, stroke, ACCENT_AMBER);
        }
        WeatherGlyph::ClearNight => {
            let r = 16.5;
            let b = (r + stroke).ceil() as i32 + 2;
            paint_sdf(
                img,
                cx as i32 - b,
                cx as i32 + b,
                cy as i32 - b,
                cy as i32 + b,
                FG_WHITE,
                |x, y| sd_moon(x, y, cx - 2.0, cy + 1.0, r).abs() - half,
            );
        }
        WeatherGlyph::PartlyCloudyDay => {
            let sun_cx = cx + 12.0;
            let sun_cy = cy - 9.0;
            let cloud_cx = cx - 4.0;
            let cloud_cy = cy + 6.0;
            let cloud_s = 0.92;
            let bound = 36;
            paint_sdf(
                img,
                cx as i32 - bound,
                cx as i32 + bound,
                cy as i32 - bound,
                cy as i32 + bound,
                ACCENT_AMBER,
                |x, y| {
                    let c_in = sd_cloud(x, y, cloud_cx, cloud_cy, cloud_s);
                    if c_in < half + 1.5 {
                        return 10.0;
                    }
                    let mut d = sd_circle(x, y, sun_cx, sun_cy, 8.5).abs() - (half * 0.85);
                    for i in 0..8 {
                        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                        let (s, c) = angle.sin_cos();
                        let ray = sd_segment(
                            x,
                            y,
                            sun_cx + c * 12.5,
                            sun_cy + s * 12.5,
                            sun_cx + c * 16.5,
                            sun_cy + s * 16.5,
                        ) - (half * 0.8);
                        d = d.min(ray);
                    }
                    d
                },
            );
            draw_cloud_outline(img, cloud_cx, cloud_cy, cloud_s, stroke, FG_WHITE);
        }
        WeatherGlyph::PartlyCloudyNight => {
            let moon_cx = cx + 11.0;
            let moon_cy = cy - 9.0;
            let cloud_cx = cx - 4.0;
            let cloud_cy = cy + 6.0;
            let cloud_s = 0.92;
            let bound = 36;
            paint_sdf(
                img,
                cx as i32 - bound,
                cx as i32 + bound,
                cy as i32 - bound,
                cy as i32 + bound,
                FG_GRAY,
                |x, y| {
                    let c_in = sd_cloud(x, y, cloud_cx, cloud_cy, cloud_s);
                    if c_in < half + 1.5 {
                        return 10.0;
                    }
                    sd_moon(x, y, moon_cx, moon_cy, 10.5).abs() - (half * 0.85)
                },
            );
            draw_cloud_outline(img, cloud_cx, cloud_cy, cloud_s, stroke, FG_WHITE);
        }
        WeatherGlyph::Cloudy => {
            draw_cloud_outline(img, cx, cy + 2.0, 1.05, stroke, FG_WHITE);
        }
        WeatherGlyph::Fog => {
            draw_cloud_outline(img, cx, cy - 5.0, 0.92, stroke, FG_WHITE);
            draw_capsule(
                img,
                cx - 18.0,
                cy + 13.0,
                cx + 18.0,
                cy + 13.0,
                2.0,
                FG_GRAY,
            );
            draw_capsule(
                img,
                cx - 12.0,
                cy + 20.0,
                cx + 14.0,
                cy + 20.0,
                2.0,
                FG_GRAY,
            );
        }
        WeatherGlyph::Rain => {
            draw_cloud_outline(img, cx, cy - 6.0, 0.92, stroke, FG_WHITE);
            for dx in [-11.0_f32, 0.0, 11.0] {
                draw_capsule(
                    img,
                    cx + dx + 1.5,
                    cy + 11.5,
                    cx + dx - 2.0,
                    cy + 20.5,
                    2.1,
                    ACCENT_BLUE,
                );
            }
        }
        WeatherGlyph::Snow => {
            draw_cloud_outline(img, cx, cy - 6.0, 0.92, stroke, FG_WHITE);
            for (dx, dy) in [(-11.0_f32, 15.0_f32), (0.0, 18.5), (11.0, 15.0)] {
                let sx = cx + dx;
                let sy = cy + dy;
                paint_sdf(
                    img,
                    sx as i32 - 6,
                    sx as i32 + 6,
                    sy as i32 - 6,
                    sy as i32 + 6,
                    ACCENT_BLUE,
                    |x, y| sd_circle(x, y, sx, sy, 2.8),
                );
            }
        }
        WeatherGlyph::Thunderstorm => {
            draw_cloud_outline(img, cx, cy - 7.0, 0.92, stroke, FG_WHITE);
            // Crisp zigzag lightning bolt in red accent
            draw_capsule(
                img,
                cx + 2.0,
                cy + 8.0,
                cx - 4.0,
                cy + 16.5,
                2.2,
                ACCENT_RED,
            );
            draw_capsule(
                img,
                cx - 4.0,
                cy + 16.5,
                cx + 3.0,
                cy + 16.5,
                2.0,
                ACCENT_RED,
            );
            draw_capsule(
                img,
                cx + 3.0,
                cy + 16.5,
                cx - 2.5,
                cy + 25.0,
                2.2,
                ACCENT_RED,
            );
        }
        WeatherGlyph::Offline => {
            draw_cloud_outline(img, cx, cy, 0.95, stroke, FG_GRAY);
            draw_capsule(
                img,
                cx - 19.0,
                cy + 17.0,
                cx + 19.0,
                cy - 17.0,
                2.1,
                FG_GRAY,
            );
        }
    }
}

fn measure_text(font: &FontRef<'_>, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    text.chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum()
}

fn draw_text_at(
    img: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    size: f32,
    start_x: f32,
    baseline_y: f32,
    rgb: [u8; 3],
) -> f32 {
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let mut x = start_x;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(outline) =
            font.outline_glyph(id.with_scale_and_position(scale, point(x, baseline_y)))
        {
            let bounds = outline.px_bounds();
            outline.draw(|px, py, coverage| {
                let xx = px as i32 + bounds.min.x as i32;
                let yy = py as i32 + bounds.min.y as i32;
                blend_pixel(img, xx, yy, rgb, coverage);
            });
        }
        x += scaled.h_advance(id);
    }
    x
}

fn draw_text_centered(
    img: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    size: f32,
    baseline_y: f32,
    rgb: [u8; 3],
) {
    let w = measure_text(font, text, size);
    let x = ((SIZE as f32 - w) * 0.5).max(14.0);
    draw_text_at(img, font, text, size, x, baseline_y, rgb);
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn encode_png(img: RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

pub fn render_current(
    data: &WeatherData,
    unit: TempUnit,
    city_label: Option<&str>,
) -> Result<Vec<u8>, String> {
    let font = FontRef::try_from_slice(FONT).map_err(|e| e.to_string())?;
    let mut img = RgbaImage::from_pixel(SIZE, SIZE, Rgba(BG_BLACK));
    let visual = map_wmo(data.weather_code, data.is_day);
    let temp = unit.format_temp(data.temp_c);

    if let Some(city) = city_label.map(str::trim).filter(|s| !s.is_empty()) {
        draw_glyph(&mut img, visual.glyph, 72.0, 42.0);
        let temp_size = if temp.chars().count() > 5 { 34.0 } else { 38.0 };
        draw_text_centered(&mut img, &font, &temp, temp_size, 102.0, FG_WHITE);
        let short_city = truncate_label(city, 11);
        draw_text_centered(&mut img, &font, &short_city, 17.5, 126.0, FG_GRAY);
    } else {
        draw_glyph(&mut img, visual.glyph, 72.0, 46.0);
        let temp_size = if temp.chars().count() > 5 { 40.0 } else { 44.0 };
        draw_text_centered(&mut img, &font, &temp, temp_size, 116.0, FG_WHITE);
    }

    encode_png(img)
}

pub fn render_forecast(
    day_data: &DailyForecast,
    unit: TempUnit,
    day: ForecastDay,
    lang: &str,
) -> Result<Vec<u8>, String> {
    let font = FontRef::try_from_slice(FONT).map_err(|e| e.to_string())?;
    let mut img = RgbaImage::from_pixel(SIZE, SIZE, Rgba(BG_BLACK));
    let visual = map_wmo(day_data.weather_code, true);
    draw_glyph(&mut img, visual.glyph, 72.0, 41.0);

    let min_txt = unit.format_short(day_data.temp_min_c);
    let sep = " / ";
    let max_txt = unit.format_short(day_data.temp_max_c);
    let combined_len = min_txt.chars().count() + sep.len() + max_txt.chars().count();
    let font_size = if combined_len > 9 { 24.0 } else { 28.0 };
    let total_w = measure_text(&font, &min_txt, font_size)
        + measure_text(&font, sep, font_size)
        + measure_text(&font, &max_txt, font_size);
    let start_x = ((SIZE as f32 - total_w) * 0.5).max(14.0);
    let x1 = draw_text_at(
        &mut img, &font, &min_txt, font_size, start_x, 102.0, FG_GRAY,
    );
    let x2 = draw_text_at(&mut img, &font, sep, font_size, x1, 102.0, FG_GRAY);
    draw_text_at(&mut img, &font, &max_txt, font_size, x2, 102.0, FG_WHITE);

    let label = match (day, lang.starts_with("fr")) {
        (ForecastDay::Today, true) => "Auj.",
        (ForecastDay::Tomorrow, true) => "Dem.",
        (ForecastDay::Today, false) => "Today",
        (ForecastDay::Tomorrow, false) => "Tom.",
    };
    draw_text_centered(&mut img, &font, label, 18.0, 126.0, FG_GRAY);

    encode_png(img)
}

pub fn render_offline() -> Result<Vec<u8>, String> {
    let font = FontRef::try_from_slice(FONT).map_err(|e| e.to_string())?;
    let mut img = RgbaImage::from_pixel(SIZE, SIZE, Rgba(BG_BLACK));
    draw_glyph(&mut img, WeatherGlyph::Offline, 72.0, 46.0);
    draw_text_centered(&mut img, &font, "--", 42.0, 114.0, FG_GRAY);
    encode_png(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_data(code: u8, is_day: bool) -> WeatherData {
        WeatherData {
            temp_c: 21.4,
            weather_code: code,
            is_day,
            today: DailyForecast {
                weather_code: code,
                temp_min_c: 12.0,
                temp_max_c: 23.0,
            },
            tomorrow: Some(DailyForecast {
                weather_code: 61,
                temp_min_c: 9.0,
                temp_max_c: 17.0,
            }),
            resolved_name: Some("Paris".into()),
        }
    }

    #[test]
    fn rendered_current_has_expected_size_and_opaque_black_background() {
        let png = render_current(&sample_data(0, true), TempUnit::Celsius, Some("Paris")).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (144, 144));
        // Corners outside 80% safe zone must remain opaque #08080A
        for (x, y) in [(0, 0), (143, 0), (0, 143), (143, 143), (4, 4), (139, 139)] {
            assert_eq!(img.get_pixel(x, y).0, BG_BLACK);
        }
        // All pixels must be fully opaque
        assert!(img.pixels().all(|p| p[3] == 255));
    }

    #[test]
    fn rendered_forecast_and_offline_have_opaque_background() {
        let data = sample_data(61, true);
        let png_forecast =
            render_forecast(&data.today, TempUnit::Fahrenheit, ForecastDay::Today, "fr").unwrap();
        let img_f = image::load_from_memory(&png_forecast).unwrap().to_rgba8();
        assert_eq!((img_f.width(), img_f.height()), (144, 144));
        assert_eq!(img_f.get_pixel(0, 0).0, BG_BLACK);
        assert!(img_f.pixels().all(|p| p[3] == 255));

        let png_off = render_offline().unwrap();
        let img_o = image::load_from_memory(&png_off).unwrap().to_rgba8();
        assert_eq!((img_o.width(), img_o.height()), (144, 144));
        assert_eq!(img_o.get_pixel(0, 0).0, BG_BLACK);
        assert!(img_o.pixels().all(|p| p[3] == 255));
    }
}
