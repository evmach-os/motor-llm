//! O áudio que o programa devolve: ler e gravar WAV PCM de 16 bits, cortar no tempo pedido e emendar o fim no começo.

/// Amostras intercaladas (esquerda, direita, …).
#[derive(Clone, Debug, PartialEq)]
pub struct Onda {
    pub taxa_hz: u32,
    pub canais: u16,
    pub amostras: Vec<i16>,
}

impl Onda {
    pub fn ler(b: &[u8]) -> Result<Self, String> {
        let ruim = |m: &str| format!("o áudio devolvido não é um WAV de 16 bits: {m}");
        if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
            return Err(ruim("cabeçalho desconhecido"));
        }
        let u16_em = |i: usize| b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]));
        let u32_em = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
        let (mut i, mut formato) = (12, None);
        while let (Some(nome), Some(n)) = (b.get(i..i + 4), u32_em(i + 4)) {
            let (ini, n) = (i + 8, n as usize);
            if nome == b"fmt " {
                let campos = (u16_em(ini), u16_em(ini + 2), u32_em(ini + 4), u16_em(ini + 14));
                let (Some(tipo), Some(canais), Some(taxa), Some(bits)) = campos else { return Err(ruim("formato cortado")) };
                // 0xFFFE = o formato estendido, que diz o mesmo nos campos de sempre
                if !matches!(tipo, 1 | 0xFFFE) || bits != 16 || canais == 0 || taxa == 0 {
                    return Err(ruim(&format!("formato {tipo}, {bits} bits, {canais} canais")));
                }
                formato = Some((canais, taxa));
            } else if nome == b"data" {
                let (canais, taxa_hz) = formato.ok_or_else(|| ruim("os dados vieram antes do formato"))?;
                // quem grava em fluxo pode não saber o tamanho: vale até o fim
                let dados = &b[ini..ini.saturating_add(n).min(b.len())];
                let quadro = usize::from(canais) * 2;
                let dados = &dados[..dados.len() / quadro * quadro];
                let amostras = dados.as_chunks::<2>().0.iter().map(|x| i16::from_le_bytes(*x)).collect();
                return Ok(Self { taxa_hz, canais, amostras });
            }
            i = ini.saturating_add(n).saturating_add(n % 2);
        }
        Err(ruim("sem dados"))
    }

    pub fn wav(&self) -> Vec<u8> {
        let n = (self.amostras.len() * 2) as u32;
        let quadro = u32::from(self.canais) * 2;
        let mut b = Vec::with_capacity(44 + n as usize);
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + n).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&self.canais.to_le_bytes());
        b.extend_from_slice(&self.taxa_hz.to_le_bytes());
        b.extend_from_slice(&(self.taxa_hz * quadro).to_le_bytes());
        b.extend_from_slice(&(quadro as u16).to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&n.to_le_bytes());
        self.amostras.iter().for_each(|a| b.extend_from_slice(&a.to_le_bytes()));
        b
    }

    pub fn quadros(&self) -> usize {
        self.amostras.len() / usize::from(self.canais)
    }

    pub fn segundos(&self) -> f64 {
        self.quadros() as f64 / f64::from(self.taxa_hz)
    }

    /// Sem som nenhum: o modelo falhou sem dizer.
    pub fn muda(&self) -> bool {
        self.amostras.iter().all(|a| a.unsigned_abs() < 8)
    }

    fn em_quadros(&self, segundos: f64) -> usize {
        (segundos * f64::from(self.taxa_hz)).round().max(0.0) as usize
    }

    /// O que passar do tempo sai, com 20 ms de queda para não estalar.
    pub fn cortar(&mut self, segundos: f64) {
        let (fica, canais) = (self.em_quadros(segundos), usize::from(self.canais));
        if fica == 0 || self.quadros() <= fica {
            return;
        }
        self.amostras.truncate(fica * canais);
        let queda = self.em_quadros(0.02).min(fica);
        for i in 0..queda {
            let ganho = i as f64 / queda as f64;
            for a in &mut self.amostras[(fica - 1 - i) * canais..(fica - i) * canais] {
                *a = (f64::from(*a) * ganho) as i16;
            }
        }
    }

    /// Emenda o fim no começo: fica com `segundos` e mistura no início o que vinha depois do corte (`sobra` segundos), que sai
    /// aos poucos enquanto o começo entra. A última amostra continua na primeira, então o trecho repete sem estalo nem buraco.
    pub fn emendar(&mut self, segundos: f64, sobra: f64) -> Result<(), String> {
        let canais = usize::from(self.canais);
        let sobra = self.em_quadros(sobra).max(1);
        let total = self.quadros();
        if total <= sobra * 2 {
            return Err(format!("o som saiu curto demais para emendar ({:.1} s)", self.segundos()));
        }
        // veio um pouco mais curto que o pedido: a emenda não encolhe
        let fica = self.em_quadros(segundos).min(total - sobra);
        for i in 0..sobra {
            // potência constante: o volume não afunda no meio da mistura
            let t = (i as f64 / sobra as f64) * std::f64::consts::FRAC_PI_2;
            for c in 0..canais {
                let (comeco, depois) = (f64::from(self.amostras[i * canais + c]), f64::from(self.amostras[(fica + i) * canais + c]));
                self.amostras[i * canais + c] = (depois * t.cos() + comeco * t.sin()).round().clamp(-32768.0, 32767.0) as i16;
            }
        }
        self.amostras.truncate(fica * canais);
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn tom(segundos: f64, canais: u16) -> Onda {
        let taxa_hz = 8000;
        let n = (segundos * f64::from(taxa_hz)) as usize;
        // uma frequência que não fecha ciclo nenhum: sem emenda, o fim e o começo não casam
        let a = |i: usize| ((i as f64 * 0.137).sin() * 12000.0) as i16;
        Onda { taxa_hz, canais, amostras: (0..n).flat_map(|i| (0..canais).map(move |_| a(i))).collect() }
    }

    #[test]
    fn grava_e_le_igual() {
        let o = tom(0.5, 2);
        let b = o.wav();
        assert_eq!(b.len(), 44 + o.amostras.len() * 2);
        assert_eq!(Onda::ler(&b).unwrap(), o);
        // com um bloco desconhecido antes dos dados
        let mut c = b[..36].to_vec();
        c.extend_from_slice(b"LIST\x03\x00\x00\x00abc\x00");
        c.extend_from_slice(&b[36..]);
        assert_eq!(Onda::ler(&c).unwrap(), o);
        for ruim in [&b[..10], b"RIFF1234WAVEnada", &b[..36]] {
            assert!(Onda::ler(ruim).is_err());
        }
    }

    #[test]
    fn corta_no_tempo_sem_estalo() {
        let mut o = tom(2.0, 2);
        o.cortar(1.5);
        assert_eq!(o.quadros(), 12000);
        assert_eq!(&o.amostras[o.amostras.len() - 2..], [0, 0]);
        let igual = o.clone();
        o.cortar(3.0);
        assert_eq!(o, igual, "mais curto que o pedido: não mexe");
    }

    #[test]
    fn a_emenda_continua_do_fim_para_o_comeco() {
        for canais in [1, 2] {
            let inteiro = tom(3.0, canais);
            let mut o = inteiro.clone();
            o.emendar(2.0, 0.5).unwrap();
            assert_eq!(o.quadros(), 16000);
            // a primeira amostra é a que vinha logo depois da última
            assert_eq!(o.amostras[0], inteiro.amostras[16000 * usize::from(canais)]);
            assert_eq!(o.amostras.last(), inteiro.amostras.get(16000 * usize::from(canais) - 1));
            // depois da mistura, é o som original
            let depois = 4000 * usize::from(canais);
            assert_eq!(o.amostras[depois..], inteiro.amostras[depois..o.amostras.len()]);
        }
        assert!(tom(0.5, 1).emendar(0.4, 0.5).is_err());
    }

    #[test]
    fn reconhece_o_silencio() {
        assert!(Onda { taxa_hz: 48000, canais: 1, amostras: vec![0, 3, -2] }.muda());
        assert!(!tom(0.1, 1).muda());
    }
}
