use super::*;
use crate::cena::{Imagem, Material};
use crate::conta::*;

/// Uma bola ondulada com listras: `n` divisões.
fn bola(n: usize, onda: f32) -> Cena {
    let mut c = Cena::default();
    for i in 0..=n {
        for j in 0..=n * 2 {
            let (a, b) = (i as f32 / n as f32 * std::f32::consts::PI, j as f32 / n as f32 * std::f32::consts::PI);
            let d = [a.sin() * b.sin(), a.cos(), a.sin() * b.cos()];
            c.pos.push(vezes(d, 1.0 + onda * (b * 9.0).sin() * a.sin()));
            c.nor.push(d);
            c.uv.push([j as f32 / (n * 2) as f32, i as f32 / n as f32]);
        }
    }
    let l = n * 2 + 1;
    for i in 0..n {
        for j in 0..n * 2 {
            let q = [i * l + j, (i + 1) * l + j, (i + 1) * l + j + 1, i * l + j + 1].map(|x| x as u32);
            if i + 1 < n {
                c.faces.push([q[0], q[1], q[2]]);
            }
            if i > 0 {
                c.faces.push([q[0], q[2], q[3]]);
            }
        }
    }
    c.mat = vec![0; c.faces.len()];
    c.tan = vec![[1.0, 0.0, 0.0, 1.0]; c.pos.len()];
    c.materiais = vec![Material { tex_cor: Some(0), ..Default::default() }];
    let px = |f: &dyn Fn(usize) -> [u8; 4]| Imagem { largura: 256, altura: 256, px: (0..256 * 256).map(f).collect() };
    c.imagens = vec![px(&|i| if i / 256 / 32 % 2 == 0 { [200, 40, 30, 255] } else { [30, 60, 190, 255] }), px(&|_| [255, 180, 0, 255]), px(&|_| [128, 128, 255, 255])];
    c
}

fn arquivo(c: &Cena) -> Vec<u8> {
    let png: Vec<Vec<u8>> = c.imagens.iter().map(|i| gravar_png(i).unwrap()).collect();
    c.gravar(&png, false)
}

#[test]
fn grava_e_le_de_volta() {
    let c = bola(12, 0.0);
    let v = Cena::ler(&arquivo(&c)).unwrap();
    assert_eq!((v.pos.len(), &v.faces, v.imagens.len()), (c.pos.len(), &c.faces, 3));
    assert_eq!(v.imagens[0].px, c.imagens[0].px);
}

#[test]
fn a_bola_fica_leve_e_parecida() {
    let r = otimizar(&arquivo(&bola(120, 0.01)), Uso::Longe, 0.99, &mut |p, _| assert!((0.0..=1.0).contains(&p)), &|| false).unwrap();
    assert!(r.alcancou && r.nota.imagem >= 0.99 && r.nota.contorno > 0.97, "{:?}", r.nota);
    assert!(r.depois.triangulos * 10 < r.antes.triangulos, "{:?} → {:?}", r.antes, r.depois);
    // o resultado abre, e tem tudo o que o jogo usa
    let v = Cena::ler(&r.glb).unwrap();
    assert_eq!(v.faces.len(), r.depois.triangulos);
    assert!(!v.tan.is_empty() && v.materiais[0].tex_relevo.is_some());
    assert!(v.uv.iter().flatten().all(|x| (0.0..=1.0).contains(x)));
}

#[test]
fn igual_a_si_mesma_e_diferente_de_outra() {
    let (a, outra) = (bola(40, 0.0), bola(40, 0.2));
    let cam = Camera::de(a.caixa(), 120);
    let fotos: Vec<Foto> = angulos().into_iter().map(|d| fotografar(&Pintada::nova(&a), &cam, d, false)).collect();
    assert_eq!(comparar(&fotos, &Pintada::nova(&a), &cam, 1), (1.0, 1.0));
    let (imagem, contorno) = comparar(&fotos, &Pintada::nova(&outra), &cam, 1);
    assert!(imagem < 0.95 && contorno < 0.95, "{imagem} {contorno}");
}

#[test]
fn recusas_com_o_motivo() {
    let erro = |b: &[u8]| otimizar(b, Uso::Normal, 0.99, &mut |_, _| {}, &|| false).err().unwrap();
    assert!(erro(b"nada").contains("glTF"));
    assert!(erro(&arquivo(&bola(4, 0.0))).contains("já está leve"));
    let b = arquivo(&bola(40, 0.0));
    assert!(Cena::ler(&b[..b.len() - 40]).is_err(), "cortado no meio");
    let trocar = |de: &str, para: &str| {
        // o mesmo tamanho: o cabeçalho do bloco continua certo
        assert_eq!(de.len(), para.len());
        let i = b.windows(de.len()).position(|w| w == de.as_bytes()).unwrap();
        let mut b = b.clone();
        b[i..i + de.len()].copy_from_slice(para.as_bytes());
        b
    };
    assert!(erro(&trocar(r#""scenes":[{"nodes":[0]}]"#, r#""skins":[{"joints":[0]}]"#)).contains("esqueleto"));
    assert_eq!(otimizar(&b, Uso::Normal, 0.99, &mut |_, _| {}, &|| true).err().unwrap(), "cancelada");
}

#[test]
fn o_raio_e_o_ponto_mais_perto() {
    let c = bola(60, 0.0);
    let a = Bvh::nova(&c.pos, &c.faces);
    let t = a.perto([3.0, 0.0, 0.0], |_| true).unwrap();
    assert!((t.distancia - 2.0).abs() < 0.01);
    let mut toques = Vec::new();
    a.atravessar([0.013, 0.027, 3.0], [0.0, 0.0, -1.0], 6.0, |t| toques.push(t.distancia));
    toques.sort_by(f32::total_cmp);
    assert_eq!(toques.len(), 2, "{toques:?}");
    assert!((toques[0] - 2.0).abs() < 0.01 && (toques[1] - 4.0).abs() < 0.01);
}
