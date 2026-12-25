//! Os provedores online que o motor conhece: endereço, autenticação, o que cada API aceita e os modelos
//! recomendados. Fonte: a documentação oficial de cada um, conferida em 23/12/2026 (ver `docs/ONLINE.md`).
//!
//! Duas famílias de adaptador: a Messages API nativa da Anthropic e a "compatível com OpenAI" (Chat Completions),
//! que cobre todos os outros. As diferenças entre eles (nome do teto de tokens, como ligar o raciocínio, se aceitam
//! JSON Schema…) ficam aqui, num lugar só.

/// O formato da API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familia {
    /// `POST /v1/messages` (Anthropic)
    Anthropic,
    /// `POST /chat/completions` (OpenAI e compatíveis)
    OpenAi,
}

/// Como o pedido liga e desliga o raciocínio do modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raciocinio {
    /// `thinking: {type: "adaptive"}` + `output_config.effort` (Anthropic)
    Anthropic,
    /// `reasoning_effort: low | high` (OpenAI, Google, xAI)
    Esforco,
    /// `thinking: {type: "enabled" | "disabled"}` (DeepSeek, Z.ai)
    Thinking,
    /// `chat_template_kwargs: {enable_thinking}` (NVIDIA Nemotron 3)
    ChatTemplate,
    /// `reasoning: {enabled}` (OpenRouter, que repassa ao modelo)
    OpenRouter,
    /// sempre pensa e não tem como desligar (MiniMax M4)
    Fixo,
}

/// Como o pedido pede uma resposta em JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Json {
    /// `response_format: {type: "json_schema"}` (ou `output_config.format` na Anthropic): o provedor garante o esquema
    Esquema,
    /// só `response_format: {type: "json_object"}`: o esquema vai no system e o motor confere o JSON no fim
    Objeto,
    /// nada no pedido: o esquema vai no system e o motor confere o JSON no fim
    Instrucao,
}

/// Um modelo sugerido na tela (nome conferido na documentação do provedor).
#[derive(Debug)]
pub struct Recomendado {
    pub modelo: &'static str,
    pub descricao: &'static str,
    pub imagem: bool,
    /// Preço de tabela em US$ por milhão de tokens (entrada, saída), da página oficial de preços do provedor em 23/12/2026; 0 =
    /// ele não publica. É o da faixa comum: a OpenAI (acima de 272 mil tokens de entrada) e a xAI (a partir de 200 mil) cobram
    /// mais nos pedidos longos. Quando o preço varia no tempo, vale o maior: o DeepSeek no horário de pico e o Gemini 3.8 Flash
    /// a partir de 01/01/2027.
    pub preco: (f64, f64),
    /// tokens de entrada e saída que o modelo aceita, da documentação oficial; 0 = ela não diz
    pub contexto: u32,
}

#[derive(Debug)]
pub struct Provedor {
    pub id: &'static str,
    pub nome: &'static str,
    pub familia: Familia,
    pub url_padrao: &'static str,
    /// onde criar a chave
    pub site_chaves: &'static str,
    /// a variável de ambiente que liga o teste ao vivo deste provedor (`cargo test`); sem ela, o teste é pulado
    pub var_teste: &'static str,
    /// o nome do teto de tokens no corpo do pedido
    pub campo_max: &'static str,
    pub json: Json,
    pub raciocinio: Raciocinio,
    /// manda `stream_options.include_usage` (a contagem de tokens vem no último pedaço)
    pub uso_no_fluxo: bool,
    /// aceita `temperature`/`top_p` (a Anthropic tirou na versão 2026-10-21; a OpenAI recusa nos modelos que pensam)
    pub amostragem: bool,
    /// aceita `stop` (senão o motor corta sozinho no texto de parada)
    pub parar: bool,
    /// tem `GET /models` (lista e confere o modelo)
    pub lista_modelos: bool,
    /// tokens a mais no teto para o raciocínio que o provedor conta junto da resposta (com e sem "pensar")
    pub reserva: (u32, u32),
    pub recomendados: &'static [Recomendado],
    /// saíram das sugestões, mas quem já os escolheu continua com o preço, o contexto e o que eles aceitam
    pub anteriores: &'static [Recomendado],
}

pub const PROVEDORES: &[Provedor] = &[
    Provedor {
        id: "anthropic",
        nome: "Anthropic (Claude)",
        familia: Familia::Anthropic,
        url_padrao: "https://api.anthropic.com/v1",
        site_chaves: "https://platform.claude.com/settings/keys",
        var_teste: "MOTORLLM_TESTE_ANTHROPIC",
        campo_max: "max_tokens",
        json: Json::Esquema,
        raciocinio: Raciocinio::Anthropic,
        uso_no_fluxo: false,
        amostragem: false,
        parar: true,
        lista_modelos: true,
        // os Claude atuais sempre pensam um pouco (o Opus e o Sonnet 5.6 não desligam): o teto precisa de folga
        reserva: (2048, 8192),
        recomendados: &[
            Recomendado {
                modelo: "claude-opus-5-6",
                descricao: "Claude Opus 5.6 — o mais indicado para quase tudo; texto e imagem",
                imagem: true,
                preco: (4.0, 20.0),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "claude-sonnet-5-6",
                descricao: "Claude Sonnet 5.6 — rápido e capaz; texto e imagem",
                imagem: true,
                preco: (2.0, 10.0),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "claude-haiku-5-5",
                descricao: "Claude Haiku 5.5 — o mais barato e rápido; texto e imagem",
                imagem: true,
                preco: (0.1, 0.5),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "claude-fable-5-2",
                descricao: "Claude Fable 5.2 — o mais capaz, para raciocínio difícil (mais caro e lento)",
                imagem: true,
                preco: (8.0, 40.0),
                contexto: 1_000_000,
            },
        ],
        anteriores: &[
            Recomendado {
                modelo: "claude-opus-5-5",
                descricao: "Claude Opus 5.5 — a versão anterior do Opus",
                imagem: true,
                preco: (4.0, 20.0),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "claude-sonnet-5-5",
                descricao: "Claude Sonnet 5.5 — a versão anterior do Sonnet",
                imagem: true,
                preco: (2.0, 10.0),
                contexto: 1_000_000,
            },
        ],
    },
    Provedor {
        id: "openai",
        nome: "OpenAI (GPT)",
        familia: Familia::OpenAi,
        url_padrao: "https://api.openai.com/v1",
        site_chaves: "https://platform.openai.com/api-keys",
        var_teste: "MOTORLLM_TESTE_OPENAI",
        campo_max: "max_completion_tokens",
        json: Json::Esquema,
        raciocinio: Raciocinio::Esforco,
        uso_no_fluxo: true,
        amostragem: false,
        parar: false,
        lista_modelos: true,
        reserva: (2048, 8192),
        recomendados: &[
            Recomendado {
                modelo: "gpt-6.3-astra",
                descricao: "GPT-6.3 Astra — o principal da OpenAI",
                imagem: true,
                preco: (8.0, 40.0),
                contexto: 1_050_000,
            },
            Recomendado {
                modelo: "gpt-6.2-sol",
                descricao: "GPT-6.2 Sol — o do dia a dia",
                imagem: true,
                preco: (2.0, 10.0),
                contexto: 1_050_000,
            },
            Recomendado {
                modelo: "gpt-6.1-terra",
                descricao: "GPT-6.1 Terra — rápido, com visão",
                imagem: true,
                preco: (1.0, 5.0),
                contexto: 1_050_000,
            },
            Recomendado {
                modelo: "gpt-6-luna",
                descricao: "GPT-6 Luna — o mais barato",
                imagem: true,
                preco: (0.1, 0.5),
                contexto: 1_050_000,
            },
        ],
        anteriores: &[],
    },
    Provedor {
        id: "xai",
        nome: "xAI (Grok)",
        familia: Familia::OpenAi,
        url_padrao: "https://api.grok.com/v1",
        site_chaves: "https://console.x.ai",
        var_teste: "MOTORLLM_TESTE_XAI",
        campo_max: "max_completion_tokens",
        json: Json::Esquema,
        raciocinio: Raciocinio::Esforco,
        uso_no_fluxo: true,
        amostragem: false,
        parar: false,
        lista_modelos: true,
        reserva: (2048, 8192),
        recomendados: &[
            Recomendado {
                modelo: "grok-4.7",
                descricao: "Grok 4.7 — o principal (sempre raciocina)",
                imagem: true,
                preco: (2.0, 6.0),
                contexto: 500_000,
            },
            Recomendado { modelo: "grok-4.3", descricao: "Grok 4.3 — mais leve", imagem: true, preco: (1.25, 2.5), contexto: 1_000_000 },
            Recomendado {
                modelo: "grok-4.20-0309-non-reasoning",
                descricao: "Grok 4.20 sem raciocínio — resposta direta, mais rápida",
                imagem: true,
                preco: (1.25, 2.5),
                contexto: 1_000_000,
            },
        ],
        anteriores: &[],
    },
    Provedor {
        id: "nvidia",
        nome: "NVIDIA (Nemotron)",
        familia: Familia::OpenAi,
        url_padrao: "https://integrate.api.nvidia.com/v1",
        site_chaves: "https://build.nvidia.com",
        var_teste: "MOTORLLM_TESTE_NVIDIA",
        campo_max: "max_tokens",
        json: Json::Instrucao,
        raciocinio: Raciocinio::ChatTemplate,
        uso_no_fluxo: true,
        amostragem: true,
        parar: true,
        lista_modelos: true,
        reserva: (0, 8192),
        recomendados: &[
            Recomendado {
                modelo: "nvidia/nemotron-3-ultra-550b-a55b",
                descricao: "Nemotron 3 Ultra — o maior",
                imagem: false,
                preco: (0.0, 0.0),
                contexto: 0,
            },
            Recomendado {
                modelo: "nvidia/nemotron-3.5-lightning-30b-a3b",
                descricao: "Nemotron 3.5 Lightning — pequeno e rápido",
                imagem: false,
                preco: (0.0, 0.0),
                contexto: 0,
            },
            Recomendado {
                modelo: "nvidia/nemotron-3.5-super-vl-120b-a12b",
                descricao: "Nemotron 3.5 Super VL — com visão (imagem)",
                imagem: true,
                preco: (0.0, 0.0),
                contexto: 0,
            },
        ],
        anteriores: &[
            Recomendado {
                modelo: "nvidia/nemotron-3-super-120b-a12b",
                descricao: "Nemotron 3 Super — o equilíbrio da família",
                imagem: false,
                preco: (0.0, 0.0),
                contexto: 0,
            },
            Recomendado {
                modelo: "nvidia/nemotron-3-nano-30b-a3b",
                descricao: "Nemotron 3 Nano — pequeno e rápido",
                imagem: false,
                preco: (0.0, 0.0),
                contexto: 0,
            },
        ],
    },
    Provedor {
        id: "google",
        nome: "Google (Gemini)",
        familia: Familia::OpenAi,
        url_padrao: "https://generativelanguage.googleapis.com/v1beta/openai",
        site_chaves: "https://aistudio.google.com/apikey",
        var_teste: "MOTORLLM_TESTE_GOOGLE",
        campo_max: "max_tokens",
        json: Json::Esquema,
        raciocinio: Raciocinio::Esforco,
        uso_no_fluxo: true,
        amostragem: true,
        parar: true,
        lista_modelos: true,
        // o Gemini 3 em diante não desliga o raciocínio
        reserva: (2048, 8192),
        recomendados: &[
            Recomendado {
                modelo: "gemini-4-neon",
                descricao: "Gemini 4 Neon — o do dia a dia: rápido e capaz; texto e imagem",
                imagem: true,
                preco: (3.0, 15.0),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "gemini-3.8-flash",
                descricao: "Gemini 3.8 Flash — da geração anterior, mais barato; texto e imagem",
                imagem: true,
                preco: (1.5, 7.5),
                contexto: 0,
            },
            Recomendado {
                modelo: "gemini-3.5-flash-lite",
                descricao: "Gemini 3.5 Flash-Lite — o mais barato",
                imagem: true,
                preco: (0.3, 2.5),
                contexto: 0,
            },
            Recomendado {
                modelo: "gemini-4-carbon",
                descricao: "Gemini 4 Carbon — o de raciocínio mais forte",
                imagem: true,
                preco: (4.0, 20.0),
                contexto: 1_000_000,
            },
        ],
        anteriores: &[],
    },
    Provedor {
        id: "deepseek",
        nome: "DeepSeek",
        familia: Familia::OpenAi,
        url_padrao: "https://api.deepseek.com",
        site_chaves: "https://platform.deepseek.com/api_keys",
        var_teste: "MOTORLLM_TESTE_DEEPSEEK",
        campo_max: "max_tokens",
        json: Json::Objeto,
        raciocinio: Raciocinio::Thinking,
        uso_no_fluxo: true,
        amostragem: true,
        parar: true,
        lista_modelos: true,
        reserva: (0, 8192),
        recomendados: &[
            Recomendado {
                modelo: "deepseek-flash",
                descricao: "DeepSeek V4.1 Flash — rápido e barato; texto e imagem",
                imagem: true,
                preco: (0.3, 1.2),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "deepseek-v4-pro",
                descricao: "DeepSeek V4 Pro — o mais capaz; só texto",
                imagem: false,
                preco: (1.32, 3.96),
                contexto: 1_000_000,
            },
        ],
        anteriores: &[],
    },
    Provedor {
        id: "minimax",
        nome: "MiniMax",
        familia: Familia::OpenAi,
        url_padrao: "https://api.minimax.io/v1",
        site_chaves: "https://platform.minimax.io",
        var_teste: "MOTORLLM_TESTE_MINIMAX",
        campo_max: "max_completion_tokens",
        json: Json::Instrucao,
        raciocinio: Raciocinio::Fixo,
        uso_no_fluxo: true,
        amostragem: false,
        parar: false,
        lista_modelos: false,
        reserva: (4096, 8192),
        recomendados: &[
            Recomendado {
                modelo: "MiniMax-M4",
                descricao: "MiniMax M4 — o principal (sempre raciocina)",
                imagem: true,
                preco: (0.8, 3.1),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "MiniMax-M4-Highspeed",
                descricao: "MiniMax M4 Highspeed — o mesmo, mais rápido",
                imagem: true,
                preco: (1.6, 6.2),
                contexto: 0,
            },
            Recomendado {
                modelo: "MiniMax-M3.1-Flash",
                descricao: "MiniMax M3.1 Flash — leve",
                imagem: true,
                preco: (0.15, 0.6),
                contexto: 1_000_000,
            },
        ],
        anteriores: &[],
    },
    Provedor {
        id: "zai",
        nome: "Z.ai (GLM)",
        familia: Familia::OpenAi,
        url_padrao: "https://api.z.ai/api/paas/v4",
        site_chaves: "https://z.ai/manage-apikey/apikey-list",
        var_teste: "MOTORLLM_TESTE_ZAI",
        campo_max: "max_tokens",
        json: Json::Objeto,
        raciocinio: Raciocinio::Thinking,
        uso_no_fluxo: true,
        amostragem: true,
        parar: true,
        lista_modelos: false,
        reserva: (0, 8192),
        recomendados: &[
            Recomendado {
                modelo: "glm-5.4",
                descricao: "GLM-5.4 — o principal; texto e imagem",
                imagem: true,
                preco: (1.4, 4.4),
                contexto: 1_000_000,
            },
            Recomendado {
                modelo: "glm-5.3-flash",
                descricao: "GLM-5.3 Flash — rápido; texto e imagem",
                imagem: true,
                preco: (0.15, 0.5),
                contexto: 1_000_000,
            },
            Recomendado { modelo: "glm-5.2", descricao: "GLM-5.2 — só texto", imagem: false, preco: (1.4, 4.4), contexto: 1_000_000 },
        ],
        anteriores: &[],
    },
    Provedor {
        id: "openrouter",
        nome: "OpenRouter",
        familia: Familia::OpenAi,
        url_padrao: "https://openrouter.ai/api/v1",
        site_chaves: "https://openrouter.ai/settings/keys",
        var_teste: "MOTORLLM_TESTE_OPENROUTER",
        campo_max: "max_tokens",
        json: Json::Esquema,
        raciocinio: Raciocinio::OpenRouter,
        // o OpenRouter manda a contagem (com o custo) sempre; o `stream_options` lá está obsoleto
        uso_no_fluxo: false,
        amostragem: true,
        parar: true,
        lista_modelos: true,
        reserva: (0, 8192),
        recomendados: &[Recomendado {
            modelo: "openrouter/auto",
            descricao: "Roteador automático do OpenRouter (escolhe o modelo a cada pedido)",
            imagem: true,
            preco: (0.0, 0.0),
            contexto: 0,
        }],
        anteriores: &[],
    },
];

pub fn provedor(id: &str) -> Option<&'static Provedor> {
    PROVEDORES.iter().find(|p| p.id == id)
}

impl Provedor {
    pub fn recomendado(&self, modelo: &str) -> Option<&'static Recomendado> {
        self.recomendados.iter().chain(self.anteriores).find(|r| r.modelo == modelo)
    }

    /// O modelo aceita imagem? A tabela dos recomendados, senão o que se sabe do nome.
    pub fn aceita_imagem(&self, modelo: &str) -> bool {
        if let Some(r) = self.recomendado(modelo) {
            return r.imagem;
        }
        let m = modelo.to_ascii_lowercase();
        match self.id {
            "anthropic" | "google" | "minimax" => true,
            "openai" => !m.starts_with("o1-mini"),
            "xai" => m.starts_with("grok-4"),
            "nvidia" => m.contains("-vl") || m.contains("vision"),
            "deepseek" => m.contains("flash"),
            "zai" => m.contains("5.4") || m.contains("5.3-flash") || m.contains('v'),
            _ => false,
        }
    }

    /// Os Claude 5.6 recusam a conversa quando algo antes de um bloco de raciocínio mudou (o system de uma sessão reaberta, as
    /// ferramentas). Com esta opção, eles descartam o bloco e respondem.
    pub fn descarta_raciocinio(&self, modelo: &str) -> bool {
        self.familia == Familia::Anthropic && ["opus-5-6", "sonnet-5-6"].iter().any(|m| modelo.contains(m))
    }

    /// Os Claude da geração atual (pensamento adaptativo e `effort`); os antigos não aceitam esses campos.
    pub fn anthropic_atual(modelo: &str) -> bool {
        ["opus-5", "sonnet-5", "haiku-5", "fable", "mythos", "opus-4-6", "opus-4-7", "opus-4-8", "sonnet-4-6"]
            .iter()
            .any(|f| modelo.contains(f))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_catalogo_tem_os_modelos_de_agora_e_nao_esquece_os_de_antes() {
        let a = provedor("anthropic").unwrap();
        let nomes: Vec<&str> = a.recomendados.iter().map(|r| r.modelo).collect();
        assert_eq!(nomes, ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5", "claude-fable-5-2"]);
        // quem já tinha escolhido o anterior não perde o preço nem o contexto
        let velho = a.recomendado("claude-sonnet-5-5").unwrap();
        assert_eq!((velho.preco, velho.contexto), ((2.0, 10.0), 1_000_000));
        assert!(provedor("nvidia").unwrap().recomendado("nvidia/nemotron-3-super-120b-a12b").is_some());
        for p in PROVEDORES {
            for r in p.recomendados.iter().chain(p.anteriores) {
                assert_eq!(r.preco.0 > 0.0, r.preco.1 > 0.0, "{}", r.modelo);
                assert!(r.preco.1 >= r.preco.0, "{}", r.modelo);
            }
            assert!(!p.anteriores.iter().any(|v| p.recomendados.iter().any(|r| r.modelo == v.modelo)), "{}", p.id);
        }
    }
}
