// Shared by the Windows executable resources and the native tray icon.
pub fn pixels(size: u32, template: bool) -> Vec<u8> {
    let mut rgba = vec![0; (size * size * 4) as usize];
    let scale = 32. / size as f32;
    for y in 0..size {
        for x in 0..size {
            let cx = (x as f32 + 0.5) * scale;
            let cy = (y as f32 + 0.5) * scale;
            for (center, top) in [(6., 19.), (16., 12.), (26., 5.)] {
                let distance = (cx - center).hypot(cy - cy.clamp(top, 27.));
                let alpha = ((3. / scale - distance / scale + 0.5).clamp(0., 1.) * 255.) as u8;
                if alpha == 0 {
                    continue;
                }
                let i = ((y * size + x) * 4) as usize;
                let color = if template {
                    [0, 0, 0, alpha]
                } else {
                    [97, 219, 184, alpha]
                };
                rgba[i..i + 4].copy_from_slice(&color);
            }
        }
    }
    rgba
}
