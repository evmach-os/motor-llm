//! Contas com vetores de três números.

pub type V3 = [f32; 3];

pub fn soma(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn menos(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn vezes(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn ponto(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cruz(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn tamanho(a: V3) -> f32 {
    ponto(a, a).sqrt()
}
/// O vetor de tamanho 1; o nulo fica nulo.
pub fn unitario(a: V3) -> V3 {
    let t = tamanho(a);
    if t > 1e-20 { vezes(a, 1.0 / t) } else { [0.0; 3] }
}
/// A mistura dos três cantos de um triângulo.
pub fn mistura<const N: usize>(p: [f32; 3], v: [[f32; N]; 3]) -> [f32; N] {
    std::array::from_fn(|k| p[0] * v[0][k] + p[1] * v[1][k] + p[2] * v[2][k])
}
pub fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
pub fn srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}
