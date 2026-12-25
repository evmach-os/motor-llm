use super::esqueleto::{Animacao, girar, vezes, zxy};
use super::seguir::{Caixa, seguir};
use super::*;

fn caixa(x: f32, y: f32, l: f32, a: f32) -> Caixa {
    Caixa { x1: x, y1: y, x2: x + l, y2: y + a }
}

#[test]
fn segue_a_pessoa_marcada_mesmo_com_outra_maior_e_quando_ela_some_um_instante() {
    let mut quadros: Vec<Vec<Caixa>> = (0..40).map(|i| vec![caixa(400.0, 50.0, 200.0, 400.0), caixa(50.0 + 2.0 * i as f32, 100.0, 80.0, 200.0)]).collect();
    for q in &mut quadros[10..15] {
        q.pop();
    }
    let (c, vistas) = seguir(&quadros, Some((90.0, 200.0)), 800.0, 600.0).unwrap();
    assert_eq!(c.len(), 40);
    assert_eq!(vistas.iter().filter(|v| !**v).count(), 5);
    assert!((c[12].x1 - 74.0).abs() < 1.0, "interpolada: {:?}", c[12]);
    assert!((c[39].x1 - 127.0).abs() < 2.0, "{:?}", c[39]);
    // sem ponto, a maior
    assert!(seguir(&quadros, None, 800.0, 600.0).unwrap().0[0].x1 > 300.0);
    assert!(seguir(&quadros, Some((790.0, 590.0)), 800.0, 600.0).unwrap_err().contains("ponto"));
    assert!(seguir(&[vec![], vec![]], None, 800.0, 600.0).is_err());
}

/// Quadril, as duas coxas e os dois pés; anda para +X virado para +X e abaixa os pés até −1 do quadril.
fn arquivo(quadros: usize) -> Vec<u8> {
    let nomes = ["Hips", "LeftLeg", "RightLeg", "LeftFoot", "RightFoot"];
    let pais = [-1i32, 0, 0, 1, 2];
    let trans = [[0.0f32; 3], [0.1, 0.0, 0.0], [-0.1, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, -1.0, 0.0]];
    let mut b = b"MOVIM01\0".to_vec();
    b.extend((quadros as u32).to_le_bytes());
    b.extend(5u32.to_le_bytes());
    b.extend(pais.iter().flat_map(|p| p.to_le_bytes()));
    for n in nomes {
        b.extend((n.len() as u32).to_le_bytes());
        b.extend(n.bytes());
    }
    let por = |v: &[f32], b: &mut Vec<u8>| b.extend(v.iter().flat_map(|x| x.to_le_bytes()));
    (0..5).for_each(|_| por(&[0.0, 0.0, 0.0, 1.0], &mut b));
    trans.iter().for_each(|t| por(t, &mut b));
    let r = std::f32::consts::FRAC_1_SQRT_2;
    for q in 0..quadros {
        por(&[0.0, r, 0.0, r], &mut b); // 90° em Y: +Z vira +X
        (1..5).for_each(|_| por(&[0.0, 0.0, 0.0, 1.0], &mut b));
        por(&[5.0 + 0.1 * q as f32, 3.0, 2.0], &mut b);
    }
    b
}

fn perto(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn a_animacao_comeca_de_frente_no_chao_e_no_centro() {
    let mut a = Animacao::ler(&arquivo(31)).unwrap();
    a.preparar(60, false, false);
    assert_eq!(a.quadros.len(), 61);
    assert!(perto(a.posicoes0[0], [0.0, 1.0, 0.0]), "{:?}", a.posicoes0[0]);
    assert!(perto(a.quadros[0].quadril, [0.0, 1.0, 0.0]), "{:?}", a.quadros[0].quadril);
    // andava para onde olhava: agora é +Z
    assert!(perto(a.quadros[60].quadril, [0.0, 1.0, 3.0]), "{:?}", a.quadros[60].quadril);
    assert!(perto(girar(a.quadros[0].giros[0], [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));
}

#[test]
fn no_lugar_e_repetindo_o_ultimo_quadro_e_igual_ao_primeiro() {
    let mut a = Animacao::ler(&arquivo(61)).unwrap();
    a.preparar(30, true, true);
    assert!(a.quadros.iter().all(|q| q.quadril[0].abs() < 1e-3 && q.quadril[2].abs() < 1e-3));
    let (p, u) = (a.quadros.first().unwrap(), a.quadros.last().unwrap());
    assert!(perto(p.quadril, u.quadril), "{:?} {:?}", p.quadril, u.quadril);
    assert!(p.giros.iter().flatten().zip(u.giros.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3));
    // com deslocamento, o caminho continua sem salto
    let mut a = Animacao::ler(&arquivo(61)).unwrap();
    a.preparar(30, false, true);
    for (i, q) in a.quadros.windows(2).enumerate() {
        assert!(((q[1].quadril[2] - q[0].quadril[2]) - 0.1).abs() < 1e-3, "quadro {i}");
    }
}

#[test]
fn arquivo_cortado_ou_estranho_e_recusado() {
    let b = arquivo(3);
    assert!(Animacao::ler(&b).is_some());
    for n in [0, 7, 15, 40, b.len() - 1] {
        assert!(Animacao::ler(&b[..n]).is_none(), "{n}");
    }
    let mut ruim = b.clone();
    let fim = ruim.len();
    ruim[fim - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(Animacao::ler(&ruim).is_none());
}

#[test]
fn os_angulos_do_bvh_refazem_a_rotacao() {
    let eixo = |i: usize, graus: f32| {
        let (s, c) = (graus.to_radians() / 2.0).sin_cos();
        let mut q = [0.0, 0.0, 0.0, c];
        q[i] = s;
        q
    };
    for [z, x, y] in [[30.0, -40.0, 75.0], [-170.0, 10.0, -100.0], [0.0, 0.0, 0.0]] {
        let r = zxy(vezes(vezes(eixo(2, z), eixo(0, x)), eixo(1, y)));
        assert!(r.iter().zip([z, x, y]).all(|(a, b)| (a - b).abs() < 0.05), "{r:?} em vez de {:?}", [z, x, y]);
    }
}

#[test]
fn o_glb_e_o_bvh_saem_inteiros() {
    let mut a = Animacao::ler(&arquivo(10)).unwrap();
    a.preparar(30, false, true);
    let g = a.glb("Andar \"rápido\"", true);
    let u = |i: usize| u32::from_le_bytes(g[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!((&g[..4], u(8)), (&b"glTF"[..], g.len()));
    let doc: Value = serde_json::from_slice(&g[20..20 + u(12)]).unwrap();
    assert_eq!(doc["extras"]["repetir"], true);
    assert_eq!(doc["animations"][0]["name"], "Andar \"rápido\"");
    assert_eq!(doc["skins"][0]["joints"].as_array().unwrap().len(), 5);
    assert_eq!(doc["animations"][0]["channels"].as_array().unwrap().len(), 6);
    let bin = 20 + u(12);
    assert_eq!((u(bin), g.len()), (doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize, bin + 8 + u(bin)));
    let bvh = a.bvh();
    assert_eq!(bvh.matches('{').count(), bvh.matches('}').count());
    let linha = bvh.lines().last().unwrap();
    assert_eq!(linha.split(' ').count(), 3 + 5 * 3);
}

#[test]
fn a_confianca_conta_como_zero_onde_a_pessoa_nao_foi_vista() {
    let pontos: Vec<f32> = (0..2 * 77).flat_map(|_| [1.0, 2.0, 0.8]).collect();
    assert!((extrair::confianca(&pontos, &[true, false]).unwrap() - 0.4).abs() < 1e-4);
    assert!(extrair::confianca(&pontos, &[true]).is_none());
}

#[test]
fn a_leitura_das_pessoas_confere_o_tamanho() {
    let mut b = 1u32.to_le_bytes().to_vec();
    b.extend([1.0f32, 2.0, 3.0, 4.0, 0.9].iter().flat_map(|x| x.to_le_bytes()));
    b.extend(0u32.to_le_bytes());
    let v = extrair::ler_pessoas(&b).unwrap();
    assert_eq!(v.iter().map(Vec::len).collect::<Vec<_>>(), [1, 0]);
    assert!(extrair::ler_pessoas(&b[..10]).is_none());
    assert!(extrair::ler_pessoas(&u32::MAX.to_le_bytes()).is_none());
}

#[test]
fn a_versao_do_blender_sai_da_pasta_e_nada_e_sobrescrito() {
    let v = |p: &str| blender::versao_da_pasta(Path::new(p));
    assert_eq!(v(r"C:\Program Files\Blender Foundation\Blender 4.5\blender.exe"), Some((4, 5)));
    assert_eq!(v(r"D:\blender-5.3.1-windows-x64\blender.exe"), Some((5, 3)));
    assert_eq!(v(r"C:\Steam\steamapps\common\Blender\blender.exe"), None);
    let p = std::env::temp_dir().join(format!("motor-movimento-{}.blend", std::process::id()));
    assert!(blender::conferir_saida(&p.to_string_lossy()).is_ok());
    std::fs::write(&p, b"x").unwrap();
    assert!(blender::conferir_saida(&p.to_string_lossy()).unwrap_err().contains("sobrescrito"));
    let _ = std::fs::remove_file(&p);
}

#[test]
fn o_trecho_nunca_e_cortado_em_silencio() {
    let q = |i, d| PedidoMovimento { inicio_s: i, duracao_s: d, ..Default::default() };
    let mut a = q(2.0, 0.0);
    conferir_trecho(&mut a, 10.0).unwrap();
    assert_eq!(a.duracao_s, 8.0);
    assert!(conferir_trecho(&mut q(0.0, 0.0), 500.0).unwrap_err().mensagem.contains("120"));
    assert!(conferir_trecho(&mut q(11.0, 0.0), 10.0).is_err());
}

#[test]
fn o_padrao_e_livre_e_o_resto_pede_aceite() {
    use modelos::Tipo;
    assert!(modelos::MODELOS[0].livre());
    for m in modelos::MODELOS {
        assert_eq!(m.livre(), m.aceite.is_empty(), "{}", m.id);
        assert_eq!(m.livre(), m.licencas.iter().all(|l| l.nome == "Apache-2.0"), "{}", m.id);
        assert_eq!(!m.livre(), m.aceite.contains("Licensed by NVIDIA Corporation under the NVIDIA Open Model License"), "{}", m.id);
        assert_eq!(m.tipo == Tipo::Completo, m.aceite.contains("SAM License"), "{}", m.id);
        for a in m.arquivos {
            assert!(a.sha256.len() == 64 && !a.url.contains("/resolve/main/") && a.url.ends_with(a.nome), "{}", a.nome);
        }
    }
}

// ─── a rede ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn as_contas_da_rede_batem_com_as_feitas_a_mao() {
    use super::rede::*;
    assert_eq!([0x3C00, 0xC000, 0x0001, 0x7BFF].map(de_f16), [1.0, -2.0, 2f32.powi(-24), 65504.0]);
    assert_eq!(espalhar(&[1.0, 2.0, 3.0], &[0, 1, 1, 3], &[2, 0, 1], 9, 3).unwrap(), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 3.0, 0.0]);
    assert!(espalhar(&[1.0], &[0, 1], &[5], 3, 3).is_none());
    // 2×2 vira 4×4 pelo meio dos pontos
    let mut s = [0.0; 4];
    ampliar(&[0.0, 1.0], [1, 2, 1], &mut s, [1, 4, 1]);
    assert_eq!(s, [0.0, 0.25, 0.75, 1.0]);
    let mut s = [0.0; 4];
    em_blocos(&[1.0, 2.0, 3.0, 4.0], [1, 1, 4], &mut s, [2, 2, 1], 2);
    assert_eq!(s, [1.0, 2.0, 3.0, 4.0]);
    // 3×3 de uns, "SAME": conta os vizinhos que existem
    let j = Janela { altura: 3, largura: 3, passo: [1, 1], margem: [1, 1] };
    let mut s = [0.0; 9];
    por_canal(&[1.0; 9], [3, 3, 1], &mut s, [3, 3, 1], &j, &[1.0; 9], &[0.0], Ativacao::Nenhuma);
    assert_eq!(s, [4.0, 6.0, 4.0, 6.0, 9.0, 6.0, 4.0, 6.0, 4.0]);
    por_canal(&[1.0; 9], [3, 3, 1], &mut s, [3, 3, 1], &j, &[1.0; 9], &[0.0], Ativacao::Relu6);
    assert_eq!(s[4], 6.0);
}

#[test]
fn a_convolucao_e_a_mesma_com_qualquer_numero_de_filtros() {
    use super::rede::*;
    let (a, l, entram) = (5, 7, 3);
    let e: Vec<f32> = (0..a * l * entram).map(|i| (i * 37 % 11) as f32 - 5.0).collect();
    for (saem, k) in [(1, 1), (17, 1), (20, 3)] {
        let pesos: Vec<f32> = (0..saem * k * k * entram).map(|i| (i * 13 % 7) as f32 - 3.0).collect();
        let vies: Vec<f32> = (0..saem).map(|i| i as f32).collect();
        let j = Janela { altura: k, largura: k, passo: [1, 1], margem: [k / 2, k / 2] };
        let mut s = vec![0.0; a * l * saem];
        conv(&e, [a, l, entram], &mut s, [a, l, saem], &j, &empacotar(&pesos, saem), &vies, Ativacao::Nenhuma);
        for y in 0..a {
            for x in 0..l {
                for f in 0..saem {
                    let mut certo = vies[f];
                    for (ky, kx) in (0..k * k).map(|i| (i / k, i % k)) {
                        let (ly, lx) = ((y + ky).wrapping_sub(k / 2), (x + kx).wrapping_sub(k / 2));
                        if ly < a && lx < l {
                            certo += (0..entram).map(|c| e[(ly * l + lx) * entram + c] * pesos[((f * k + ky) * k + kx) * entram + c]).sum::<f32>();
                        }
                    }
                    assert_eq!(s[(y * l + x) * saem + f], certo, "{saem} filtros {k}×{k} em {y},{x},{f}");
                }
            }
        }
    }
}

#[test]
fn uma_rede_cortada_e_recusada_sem_quebrar() {
    use super::rede::Rede;
    for b in [&[][..], &[0; 4], &[255; 64], &[8, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]] {
        assert!(Rede::ler(b, &["Identity"]).is_err());
    }
}

/// `MOTOR_BLAZEPOSE` = o caminho do pose_landmarker_heavy.task. Uma imagem vazia não tem ninguém.
#[test]
#[ignore = "precisa do modelo baixado"]
fn o_pacote_de_verdade_abre_e_roda() {
    let b = std::fs::read(std::env::var("MOTOR_BLAZEPOSE").unwrap()).unwrap();
    let p = pose::Pose::abrir(&b).unwrap();
    let q = crate::midia::Quadro { largura: 320, altura: 240, rgb: vec![90; 320 * 240 * 3], t_s: 0.0 };
    assert!(p.escolher(&q, None).is_none());
}

// ─── os pontos e o corpo ─────────────────────────────────────────────────────────────────────────

#[test]
fn o_recorte_gira_com_a_pessoa_e_os_pontos_voltam_para_a_imagem() {
    use super::pose::*;
    assert_eq!(ancoras().len(), 2254);
    let r = Recorte::do_corpo([100.0, 100.0], [100.0, 20.0]);
    assert!(r.giro.abs() < 1e-5 && (r.lado - 200.0).abs() < 1e-3, "{r:?}");
    // deitada para a direita: o alto do recorte aponta para a direita da imagem
    let r = Recorte::do_corpo([100.0, 100.0], [180.0, 100.0]);
    let [x, y] = r.para_a_imagem(0.5, 0.0);
    assert!((x - 200.0).abs() < 1e-3 && (y - 100.0).abs() < 1e-3, "{x} {y}");
    let mut tela = vec![128.0; 195];
    tela[33 * 5 + 1] = 160.0;
    tela[34 * 5 + 1] = 64.0;
    let mut mundo = vec![0.0; 117];
    mundo[1] = -1.0;
    let (o, proximo) = interpretar(&tela, 0.9, &mundo, &r).unwrap();
    assert!((o.mundo[0][0] - 1.0).abs() < 1e-4, "a cabeça fica à direita: {:?}", o.mundo[0]);
    assert!((proximo.giro - r.giro).abs() < 1e-3);
    assert!(interpretar(&tela, 0.2, &mundo, &r).is_none());
    mundo[5] = f32::NAN;
    assert!(interpretar(&tela, 0.9, &mundo, &r).is_none());
}

/// De pé e de frente, com os braços abertos em T; `x` anda na imagem, a 100 pontos por metro.
fn de_pe(x: f32) -> pose::Observado {
    let mut m = [[0.0f32; 3]; 33];
    let mut par = |i: usize, p: [f32; 3]| {
        m[i] = p;
        m[i + 1] = [-p[0], p[1], p[2]];
    };
    par(7, [0.08, -0.65, 0.0]);
    par(11, [0.18, -0.5, 0.0]);
    par(13, [0.46, -0.5, 0.0]);
    par(15, [0.71, -0.5, 0.0]);
    par(17, [0.79, -0.5, 0.04]);
    par(19, [0.79, -0.5, -0.04]);
    par(23, [0.1, 0.0, 0.0]);
    par(25, [0.1, 0.42, 0.0]);
    par(27, [0.1, 0.84, 0.0]);
    par(29, [0.1, 0.9, 0.05]);
    par(31, [0.1, 0.9, -0.17]);
    m[0] = [0.0, -0.625, -0.12];
    pose::Observado { mundo: m, imagem: m.map(|p| [x + p[0] * 100.0, 200.0 + p[1] * 100.0]), visivel: [0.9; 33] }
}

#[test]
fn os_pontos_viram_um_esqueleto_de_comprimento_fixo_na_mesma_pose() {
    let mut v: Vec<Option<pose::Observado>> = (0..40).map(|_| Some(de_pe(320.0))).collect();
    v[10] = None;
    let a = corpo::montar(&v, 640.0, 480.0, true, 0.3).unwrap();
    assert_eq!((a.quadros.len(), a.nomes.len(), a.pais.len(), a.posicoes0.len()), (40, 33, 33, 33));
    assert!(a.pais.iter().enumerate().all(|(i, p)| if i == 0 { *p == -1 } else { *p >= 0 && (*p as usize) < i }));
    // a pose do vídeo é a de descanso: ninguém gira, fora a cabeça, que é estimada
    for (nome, g) in a.nomes.iter().zip(&a.quadros[20].giros).filter(|(n, _)| !n.contains("Neck") && !n.contains("Head")) {
        assert!(g[3].abs() > 0.995, "{nome}: {g:?}");
    }
    let j = |n: &str| a.nomes.iter().position(|x| x == n).unwrap();
    assert!((a.posicoes0[j("LeftForeArm")][0] - 0.28).abs() < 0.01);
    assert!((a.posicoes0[j("RightShin")][1] + 0.42).abs() < 0.01);
    assert!((corpo::confianca(&v) - 0.9 * 39.0 / 40.0).abs() < 1e-3);
    assert!(corpo::montar(&[None, None], 640.0, 480.0, true, 0.3).is_none());
}

#[test]
fn o_pe_apoiado_nao_escorrega() {
    // a imagem treme e deriva devagar, com os pés parados no chão
    let v: Vec<_> = (0..60).map(|i| Some(de_pe(320.0 + 0.1 * i as f32 + if i % 2 == 0 { 0.4 } else { -0.4 }))).collect();
    let a = corpo::montar(&v, 640.0, 480.0, true, 0.0).unwrap();
    let pe = |q: &esqueleto::Quadro| a.mundo(&q.giros, q.quadril)[a.nomes.iter().position(|n| n == "LeftFoot").unwrap()].0;
    let (p0, p1) = (pe(&a.quadros[5]), pe(&a.quadros[55]));
    assert!((p0[0] - p1[0]).abs() < 0.005 && (p0[2] - p1[2]).abs() < 0.005, "{p0:?} {p1:?}");
}
