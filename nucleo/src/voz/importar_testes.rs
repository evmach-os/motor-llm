//! Só áudio sintético (tons que ligam e desligam como sílabas) e zips montados aqui.

use super::*;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

const TAXA: u32 = 16_000;

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-importar-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// "Fala" no tom dado: sílabas de 0,2 s com pausas de 0,1 s, e silêncio nas pontas.
fn fala(taxa: u32, tom: f32, segundos: f64, volume: f32, ruido: f32) -> Vec<f32> {
    let silencio = taxa as usize / 2;
    let n = (segundos * f64::from(taxa)) as usize;
    let mut semente = 1u32;
    (0..n + 2 * silencio)
        .map(|i| {
            semente = semente.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = ((semente >> 16) as f32 / 32768.0 - 1.0) * ruido;
            let t = i as f32 / taxa as f32;
            let dentro = (silencio..silencio + n).contains(&i) && (i - silencio) % (taxa as usize * 3 / 10) < taxa as usize / 5;
            r + if dentro { (t * tom * std::f32::consts::TAU).sin() * volume } else { 0.0 }
        })
        .collect()
}

fn wav_de(tom: f32, segundos: f64) -> Vec<u8> {
    em_wav(TAXA, &fala(TAXA, tom, segundos, 0.3, 0.0005))
}

fn zipar(itens: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (nome, b) in itens {
        z.start_file(*nome, SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Quantas vezes o som cruza o zero por segundo, nas partes com som: diz qual tom está ali.
fn tem_tom(x: &[f32], tom: f32) -> bool {
    let passo = tom * std::f32::consts::TAU / TAXA as f32;
    let (s, c) = x.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, v)| (s + v * (i as f32 * passo).sin(), c + v * (i as f32 * passo).cos()));
    (s * s + c * c).sqrt() / x.len() as f32 > 0.005
}

fn escolha(pessoa: &str) -> Escolha {
    Escolha { pessoa: pessoa.into(), ..Default::default() }
}

fn salvar(textos: &[(&str, &str)]) -> Salvar {
    Salvar {
        nome: "Ana".into(),
        textos: textos.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        origem: "gravada para o teste".into(),
        licenca: "CC0".into(),
        autorizada: true,
        ..Default::default()
    }
}

#[test]
fn a_emocao_e_a_pessoa_saem_do_nome() {
    let casos = [
        ("RAIVA.wav", "", Some(Emocao::Raiva)),
        ("alegria_02.wav", "", Some(Emocao::Alegre)),
        ("pacote/Ana/Tristeza/01.wav", "Ana", Some(Emocao::Triste)),
        ("Ana\\Medo\\frase 3.wav", "Ana", Some(Emocao::Medo)),
        ("Ana/Sussurro/01.wav", "Ana", Some(Emocao::Sussurro)),
        // o nome do arquivo vale mais que o da pasta
        ("neutra/surpresa-1.wav", "", Some(Emocao::Surpresa)),
        // emoUERJ
        ("emoUERJ/m01h05.wav", "m01", Some(Emocao::Alegre)),
        ("w12a01.wav", "w12", Some(Emocao::Raiva)),
        ("W03S10.WAV", "w03", Some(Emocao::Triste)),
        ("m02n01.wav", "m02", Some(Emocao::Neutra)),
        ("m02x01.wav", "", None),
        // sem saber, ninguém inventa: palavra dentro de outra e duas emoções
        ("brincadeira.wav", "", None),
        ("medo-ou-raiva.wav", "", None),
        ("gravacao 1.wav", "", None),
    ];
    for (nome, pessoa, emocao) in casos {
        assert_eq!(pelo_nome(nome), (pessoa.to_string(), emocao), "{nome}");
    }
}

#[test]
fn junta_so_a_mesma_pessoa_e_emocao() {
    let dir = pasta("junta");
    let i = Importador::abrir(&dir);
    // cada pessoa num tom
    let (m, w) = (wav_de(200.0, 3.0), wav_de(700.0, 3.0));
    let z = zipar(&[("e/m01a01.wav", &m), ("e/w01a01.wav", &w), ("e/m01a02.wav", &m), ("e/m01a03.wav", &m), ("e/m01a04.wav", &m), ("e/m01h01.wav", &m), ("e/LEIAME.txt", b"oi")]);
    let e = i.receber("pacote.zip", &z, "").unwrap();
    assert_eq!((e.gravacoes.len(), e.recusados.len()), (6, 0));
    let nunca = |_: Vec<u8>| -> Option<String> { None };
    assert!(i.montar(&escolha(""), &nunca).unwrap_err().contains("de quem"));
    let ouvidas = std::cell::Cell::new(0);
    let e = i.montar(&escolha("m01"), &|w| { ouvidas.set(ouvidas.get() + 1); assert!(w.starts_with(b"RIFF")); Some(" Sai daqui. ".into()) }).unwrap();
    // uma por uma, e montar de novo não ouve de novo
    assert_eq!(ouvidas.get(), 5);
    i.montar(&escolha("m01"), &|_| panic!("ouviu de novo")).unwrap();
    let raiva = e.montagens.iter().find(|m| m.emocao == Emocao::Raiva).unwrap();
    // quatro vezes a mesma frase: só duas entram, e a tela diz por quê
    assert!(raiva.de.len() == 2 && raiva.texto == "Sai daqui. Sai daqui.", "{raiva:?}");
    assert!(raiva.avisos[0].contains("mesma frase"), "{:?}", raiva.avisos);
    let alegre = e.montagens.iter().find(|m| m.emocao == Emocao::Alegre).unwrap();
    assert!(alegre.segundos < CURTO && alegre.avisos[0].starts_with("curto"));
    let (_, x) = ler(&std::fs::read(i.audio_da_montagem("raiva").unwrap()).unwrap()).unwrap();
    assert!(tem_tom(&x, 200.0) && !tem_tom(&x, 700.0));

    // a pessoa troca a emoção de uma e tira outra
    let ids: Vec<usize> = e.gravacoes.iter().filter(|g| g.pessoa == "m01").map(|g| g.id).collect();
    let mut q = escolha("m01");
    q.emocoes = BTreeMap::from([(ids[0], "medo".into()), (ids[1], String::new())]);
    let e = i.montar(&q, &nunca).unwrap();
    let de = |x: Emocao| e.montagens.iter().find(|m| m.emocao == x).map(|m| m.de.clone()).unwrap_or_default();
    assert_eq!((de(Emocao::Medo), de(Emocao::Raiva)), (vec![ids[0]], vec![ids[2], ids[3]]));
    i.limpar();
    assert!(!dir.join("importar-voz").exists() && i.estado().gravacoes.is_empty());
}

#[test]
fn apara_nivela_e_avisa() {
    // o silêncio das pontas sai, com e sem ruído de fundo
    for ruido in [0.0, 0.003] {
        let x = fala(TAXA, 200.0, 3.0, 0.3, ruido);
        let s = aparar(TAXA, &x).len() as f64 / f64::from(TAXA);
        assert!((2.8..3.3).contains(&s), "{ruido}: {s}");
    }
    assert!(aparar(TAXA, &vec![0.0; 16_000]).is_empty());
    // baixo e alto saem no mesmo volume, sem estourar
    let volume = |v: f32| percentil(&quadros(TAXA, &nivelar(TAXA, &fala(TAXA, 200.0, 3.0, v, 0.0))), 0.9);
    assert!((volume(0.02) - volume(0.8)).abs() < 1.0);
    assert!(nivelar(TAXA, &fala(TAXA, 200.0, 3.0, 0.8, 0.0)).iter().all(|v| v.abs() <= 0.91));

    let de = |x: Vec<f32>, taxa: u32| avisos(taxa, aparar(taxa, &x)).join("; ");
    assert_eq!(de(fala(TAXA, 200.0, 3.0, 0.3, 0.0005), TAXA), "");
    let alto: Vec<f32> = fala(TAXA, 200.0, 3.0, 2.0, 0.0).iter().map(|v| v.clamp(-1.0, 1.0)).collect();
    assert!(de(alto, TAXA).contains("estourado"));
    assert!(de(fala(TAXA, 200.0, 3.0, 0.2, 0.08), TAXA).contains("ruído"));
    assert!(de(fala(8000, 200.0, 3.0, 0.3, 0.0005), 8000).contains("telefone"));

    // uma frase só, longa demais, é cortada dentro do teto, numa pausa
    let mut x = fala(TAXA, 200.0, 20.0, 0.3, 0.0);
    let pausa = TAXA as usize * 10;
    x[pausa..pausa + TAXA as usize / 2].fill(0.0);
    let n = cortar(TAXA, &x).len();
    assert!((pausa..pausa + TAXA as usize / 2).contains(&n), "{n}");
}

#[test]
fn le_wav_de_24_bits_e_junta_taxas_diferentes() {
    let x = fala(TAXA, 200.0, 3.0, 0.3, 0.0);
    let dados: Vec<u8> = x.iter().flat_map(|v| (((v * 8_388_607.0) as i32).to_le_bytes())[..3].to_vec()).collect();
    let mut w = crate::voz::wav(TAXA, &dados);
    w[28..32].copy_from_slice(&(TAXA * 3).to_le_bytes());
    w[32..34].copy_from_slice(&3u16.to_le_bytes());
    w[34..36].copy_from_slice(&24u16.to_le_bytes());
    let (taxa, y) = ler(&w).unwrap();
    assert_eq!((taxa, y.len()), (TAXA, x.len()));
    assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-3));
    // cabeçalhos estragados não derrubam
    for n in 0..w.len().min(60) {
        let _ = ler(&w[..n]);
        let mut ruim = w[..200].to_vec();
        ruim[n] = 0xFF;
        let _ = ler(&ruim);
    }

    let i = Importador::abrir(&pasta("taxas"));
    i.receber("raiva 1.wav", &w, "").unwrap();
    i.receber("raiva 2.wav", &em_wav(48_000, &fala(48_000, 200.0, 3.0, 0.3, 0.0)), "").unwrap();
    let e = i.montar(&escolha(""), &|_| None).unwrap();
    assert!((5.8..6.8).contains(&e.montagens[0].segundos), "{:?}", e.montagens);
    let (_, y) = ler(&std::fs::read(i.audio_da_montagem("raiva").unwrap()).unwrap()).unwrap();
    assert!(tem_tom(&y[y.len() / 2..], 200.0));
    i.limpar();
}

#[test]
fn zip_malicioso_nao_sai_da_pasta() {
    let dir = pasta("zip");
    let i = Importador::abrir(&dir.join("dados"));
    let w = wav_de(200.0, 2.0);
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let ruins = ["../fora.wav", "a/../../fora.wav", "/abs.wav", "C:\\abs.wav", "..\\fora.wav", "C:/x/abs.wav"];
    for nome in ruins {
        z.start_file(nome, SimpleFileOptions::default()).unwrap();
        z.write_all(&w).unwrap();
    }
    z.add_symlink("raiva-link.wav", "../../segredo.wav", SimpleFileOptions::default()).unwrap();
    for (nome, b) in [("raiva.wav", w.as_slice()), ("medo.wav", b"nao e audio"), ("virus.exe", b"MZ"), ("__MACOSX/._raiva.wav", &w), ("triste.mp3", b"ID3")] {
        z.start_file(nome, SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    let e = i.receber("x.zip", &z.finish().unwrap().into_inner(), "").unwrap();
    assert_eq!(e.gravacoes.iter().map(|g| g.nome.as_str()).collect::<Vec<_>>(), ["raiva.wav"]);
    let motivo = |n: &str| e.recusados.iter().find(|r| r.nome == n).map(|r| r.motivo.clone()).unwrap_or_default();
    assert_eq!(e.recusados.iter().filter(|r| r.motivo.contains("sai do zip")).count(), ruins.len(), "{:?}", e.recusados);
    assert!(motivo("raiva-link.wav").contains("link") && motivo("medo.wav").contains("WAV") && motivo("triste.mp3").contains("só WAV"), "{:?}", e.recusados);
    // no disco só há o que nós nomeamos
    let tudo: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|x| x.file_name()).collect();
    assert_eq!(tudo, ["dados"]);
    let trabalho: Vec<_> = std::fs::read_dir(dir.join("dados").join("importar-voz")).unwrap().flatten().map(|x| x.file_name()).collect();
    assert_eq!(trabalho, ["0.wav"]);
    assert!(i.receber("x.zip", b"PK\x03\x04lixo", "").is_err());
}

#[test]
fn os_limites_seguram_o_zip_bomba() {
    let dir = pasta("bomba");
    let l = Limites { arquivos: 3, bytes: 400_000, bytes_por_arquivo: 200_000, segundos_por_arquivo: 5.0, itens_do_zip: 8 };
    let i = Importador::com_limites(&dir, l);
    let zeros = vec![0u8; 5 << 20];
    let bomba = zipar(&[("raiva.wav", &zeros)]);
    assert!(bomba.len() < 20_000);
    let e = i.receber("b.zip", &bomba, "").unwrap();
    assert!(e.gravacoes.is_empty() && e.recusados[0].motivo.contains("grande"), "{:?}", e.recusados);
    // a soma
    let w = wav_de(200.0, 3.5);
    let varios: Vec<(String, &[u8])> = (0..4).map(|n| (format!("raiva{n}.wav"), w.as_slice())).collect();
    let varios: Vec<(&str, &[u8])> = varios.iter().map(|(n, b)| (n.as_str(), *b)).collect();
    assert!(i.receber("c.zip", &zipar(&varios), "").unwrap_err().contains("descompactado"));
    i.limpar();
    // a quantidade e a duração
    let p = wav_de(200.0, 1.0);
    let varios: Vec<(String, &[u8])> = (0..5).map(|n| (format!("raiva{n}.wav"), p.as_slice())).collect();
    let varios: Vec<(&str, &[u8])> = varios.iter().map(|(n, b)| (n.as_str(), *b)).collect();
    assert!(i.receber("d.zip", &zipar(&varios), "").unwrap_err().contains("demais"));
    i.limpar();
    let e = i.receber("raiva.wav", &wav_de(200.0, 5.0), "").unwrap();
    assert!(e.recusados[0].motivo.contains("longo"));
    let itens: Vec<(String, &[u8])> = (0..9).map(|n| (format!("{n}.txt"), &b"x"[..])).collect();
    let itens: Vec<(&str, &[u8])> = itens.iter().map(|(n, b)| (n.as_str(), *b)).collect();
    assert!(i.receber("e.zip", &zipar(&itens), "").unwrap_err().contains("itens demais"));
}

#[test]
fn salva_so_com_autorizacao_e_texto() {
    let dir = pasta("salvar");
    let (i, v) = (Importador::abrir(&dir), Vozes::abrir(&dir));
    i.receber("raiva.wav", &wav_de(200.0, 6.0), "Sai daqui.").unwrap();
    i.receber("medo.wav", &wav_de(200.0, 6.0), "").unwrap();
    // com o texto do roteiro, não transcreve
    let e = i.montar(&escolha(""), &|_| Some("ouvido".into())).unwrap();
    let texto = |x: Emocao| e.montagens.iter().find(|m| m.emocao == x).unwrap().texto.clone();
    assert_eq!((texto(Emocao::Raiva), texto(Emocao::Medo)), ("Sai daqui.".into(), "ouvido.".into()));

    let bom = salvar(&[("raiva", "Sai daqui."), ("medo", "Tem alguém aí?")]);
    for ruim in [
        Salvar { autorizada: false, ..bom.clone() },
        Salvar { origem: String::new(), ..bom.clone() },
        Salvar { licenca: " ".into(), ..bom.clone() },
        Salvar { nome: String::new(), ..bom.clone() },
        salvar(&[]),
        salvar(&[("raiva", " ")]),
        salvar(&[("triste", "a")]),
    ] {
        assert!(i.salvar(&v, &ruim).is_err(), "{ruim:?}");
        assert!(v.listar().is_empty(), "uma voz pela metade ficou: {ruim:?}");
    }
    let (genero, faixa) = (Some(crate::voz::vozes::Genero::Feminino), Some(crate::voz::vozes::Faixa::Idoso));
    let voz = i.salvar(&v, &Salvar { genero, faixa, sintetica: Some(true), ..bom }).unwrap();
    // fica gravado com o nome que a tela e o contrato usam, e uma voz de antes abre sem isso
    let json = std::fs::read_to_string(dir.join("vozes").join(&voz.id).join("voz.json")).unwrap();
    assert!(json.contains(r#""genero": "feminino""#) && json.contains(r#""faixa": "idoso""#), "{json}");
    assert_eq!(Vozes::abrir(&dir).achar(&voz.id).unwrap().genero, genero);
    let antiga: Voz = serde_json::from_str(r#"{"id":"a","nome":"Ana"}"#).unwrap();
    assert!(antiga.genero.is_none() && antiga.faixa.is_none());
    let antiga: Voz = serde_json::from_str(r#"{"id":"a","nome":"Ana","genero":"mulher"}"#).unwrap();
    assert_eq!(antiga.genero, genero);
    assert_eq!((voz.nome.as_str(), voz.referencias.len()), ("Ana", 2));
    let r = &voz.referencias[&Emocao::Medo][0];
    assert_eq!((r.transcricao.as_str(), r.licenca.as_str()), ("Tem alguém aí?", "CC0"));
    assert_eq!(voz.procedencia().sintetica, Some(true));
    assert!(r.autorizada_em_ms > 0 && i.estado().gravacoes.is_empty());
    // mais uma, na voz que já existe
    i.receber("raiva.wav", &wav_de(200.0, 6.0), "De novo.").unwrap();
    i.montar(&escolha(""), &|_| None).unwrap();
    let voz = i.salvar(&v, &Salvar { voz: voz.id.clone(), ..salvar(&[("raiva", "De novo.")]) }).unwrap();
    assert_eq!((voz.referencias[&Emocao::Raiva].len(), v.listar().len()), (2, 1));
    assert_eq!((voz.genero, voz.faixa), (genero, faixa));
}

#[test]
fn reconhece_o_que_foi_colado_na_pasta_e_nao_mexe_no_original() {
    let dir = pasta("colado");
    let (i, v) = (Importador::abrir(&dir), Vozes::abrir(&dir));
    let ana = dir.join("vozes").join("Ana");
    std::fs::create_dir_all(ana.join("medo")).unwrap();
    std::fs::write(ana.join("raiva.wav"), wav_de(200.0, 6.0)).unwrap();
    std::fs::write(ana.join("medo").join("1.wav"), wav_de(200.0, 6.0)).unwrap();
    std::fs::write(ana.join("nota.txt"), "x").unwrap();
    assert_eq!(i.pendentes(&v), [Pendente { pasta: "Ana".into(), voz: String::new(), arquivos: 2 }]);
    for fora in ["", ".", "..", "../vozes", "Ana/medo"] {
        assert!(i.da_pasta(fora).is_err(), "{fora}");
    }
    let e = i.da_pasta("Ana").unwrap();
    assert_eq!(e.gravacoes.iter().map(|g| g.emocao).collect::<Vec<_>>(), [Some(Emocao::Medo), Some(Emocao::Raiva)]);
    i.montar(&escolha(""), &|_| None).unwrap();
    let voz = i.salvar(&v, &salvar(&[("raiva", "a"), ("medo", "b")])).unwrap();
    assert!(ana.join("raiva.wav").exists() && ana.join("medo").join("1.wav").exists());
    // nem a pasta importada nem as referências guardadas aparecem como novas
    assert_eq!(i.pendentes(&v), []);
    // colado na pasta da própria voz: vai para ela; e apagar a voz não apaga o que a pessoa pôs lá
    let solto = dir.join("vozes").join(&voz.id).join("alegre.wav");
    std::fs::write(&solto, wav_de(200.0, 6.0)).unwrap();
    assert_eq!(i.pendentes(&v), [Pendente { pasta: voz.id.clone(), voz: voz.id.clone(), arquivos: 1 }]);
    v.apagar(&voz.id).unwrap();
    assert!(solto.exists() && Vozes::abrir(&dir).listar().is_empty());
    assert_eq!(std::fs::read_dir(solto.parent().unwrap()).unwrap().count(), 1);
}

/// O texto maior que o áudio (a gravação foi cortada) é achado; os erros comuns da transcrição, não.
#[test]
fn o_texto_que_sobra_e_achado() {
    let inteiro = "Eu passei no mercado antes de vir pra cá. Comprei pão, café e umas frutas. Se você quiser, a gente come alguma coisa e depois resolve o resto.";
    assert!(texto_difere(inteiro, "Eu passei no mercado antes de vir pra cá. Comprei pão, café e umas frutas."));
    assert!(texto_difere(inteiro, "Eu passei no mercado antes de vir pra cá. Comprei pão, café e umas frutas. Se você quiser, a gente come"));
    assert!(!texto_difere(inteiro, "eu passei no mercado antes de vir para cá comprei pão café e umas frutas se você quiser a gente come alguma coisa e depois resolve o resto"));
    assert!(texto_difere("Oi, tudo bem com você?", "A porta do norte está fechada."));
    assert!(texto_difere("Oi.", "") && !texto_difere("Oi.", "oi"));
}

/// O pacote emoUERJ: seis variações de uma frase e seis de outra. Uma de cada por vez, e a que o Whisper errou fica fora.
#[test]
fn mistura_frases_diferentes() {
    let i = Importador::abrir(&pasta("mistura"));
    let (a, p) = ("Você perde tempo demais com a internet.", "De quem são essas malas que estão embaixo da mesa?");
    for n in 1..=12 {
        let dito = match n { 3 => "Sapete tempo demais com a internet.", 7 => "Esquençam as sas malas que estão embaixo da mesa.", 1..=6 => a, _ => p };
        i.receber(&format!("w01n{n:02}.wav"), &wav_de(200.0, 2.0), dito).unwrap();
    }
    let e = i.montar(&escolha("w01"), &|_| None).unwrap();
    let m = &e.montagens[0];
    assert!((ALVO..=TETO).contains(&m.segundos), "{m:?}");
    assert_eq!(m.texto, format!("{a} {p} {a} {p}"));
    assert!(m.avisos.is_empty(), "{:?}", m.avisos);

    let quatro = [a; 4].join(" ");
    assert!(repete_demais(&quatro) && !repete_demais(&m.texto) && !repete_demais(&[a; 2].join(" ")));
    // o Whisper ouviu seis onde há quatro: não é o texto que está errado
    assert!(!texto_difere(&quatro, &[a; 6].join(" ")));
}
