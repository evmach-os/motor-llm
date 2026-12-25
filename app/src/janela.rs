//! A janela do app: sem moldura do Windows (a barra de título é do próprio painel, em React), com sombra e
//! bordas de redimensionar; e o ícone na bandeja. Fechar a janela só esconde — o motor continua servindo o
//! gRPC; "Sair" na bandeja encerra de verdade.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, ResizeDirection, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::{WebContext, WebViewBuilder};

pub const TITULO: &str = "EvMach Motor LLM (protótipo)";

const ICONE_JANELA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icone-64.rgba"));
const ICONE_BANDEJA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icone-32.rgba"));

/// Fundo da janela enquanto o painel carrega (o mesmo da barra: nada de clarão branco).
const FUNDO: (u8, u8, u8, u8) = (0x0b, 0x1a, 0x2e, 0xff);

pub enum Sinal {
    Mostrar,
    Sair,
    /// Mensagem do painel (`window.ipc.postMessage`)
    Ipc(String),
    Bandeja(TrayIconEvent),
    Menu(MenuEvent),
}

pub struct Opcoes {
    pub url: String,
    pub perfil_webview: PathBuf,
    /// Abre escondida (na bandeja): o "iniciar com o Windows".
    pub na_bandeja: bool,
    /// `--remote-debugging-port` do WebView2 (validação automatizada).
    pub depuracao_remota: Option<u16>,
    /// Resumo para a dica da bandeja (ex.: "gemma-4-E2B-it na GPU 0 · 2 clientes").
    pub resumo: Box<dyn Fn() -> String>,
    /// Chamado uma vez, antes de o processo sair.
    pub ao_sair: Box<dyn FnOnce()>,
}

/// As páginas fora do Hugging Face que a tela oferece (src/lib/roteiros.ts).
const PAGINAS: [&str; 1] = ["https://zenodo.org/records/5427549"];

/// O painel só pede para abrir páginas do Hugging Face, e só com caracteres de nome de repositório, ou uma da lista
/// (a de cima ou a do núcleo: chaves e licenças).
fn link_permitido(url: &str) -> bool {
    PAGINAS.contains(&url) || nucleo::pagina_conhecida(url) || url.strip_prefix("https://huggingface.co/")
        .is_some_and(|r| r.len() < 300 && r.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.')) && !r.contains(".."))
}

fn icone_janela() -> Option<Icon> {
    Icon::from_rgba(ICONE_JANELA.to_vec(), 64, 64).ok()
}

fn icone_bandeja() -> Option<tray_icon::Icon> {
    tray_icon::Icon::from_rgba(ICONE_BANDEJA.to_vec(), 32, 32).ok()
}

/// Os argumentos do navegador do WebView2: sem os menus do Edge e sem estrangular a página em segundo
/// plano (o painel acompanha o motor pelo fluxo de eventos mesmo com a janela escondida).
fn argumentos_navegador(depuracao_remota: Option<u16>) -> String {
    let mut a = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
         --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows",
    );
    if let Some(p) = depuracao_remota {
        a.push_str(&format!(" --remote-debugging-address=127.0.0.1 --remote-debugging-port={p}"));
    }
    a
}

#[cfg(windows)]
fn com_argumentos<'a>(construtor: WebViewBuilder<'a>, argumentos: &str) -> WebViewBuilder<'a> {
    use wry::WebViewBuilderExtWindows;
    // teclas de navegador (F5, Ctrl+R, Ctrl+P…) só em debug
    construtor.with_additional_browser_args(argumentos).with_browser_accelerator_keys(cfg!(debug_assertions))
}

#[cfg(not(windows))]
fn com_argumentos<'a>(construtor: WebViewBuilder<'a>, _argumentos: &str) -> WebViewBuilder<'a> {
    construtor
}

/// `app-region: drag` no CSS vira área de título do Windows (arrastar, duplo clique maximiza, Snap).
#[cfg(windows)]
fn regiao_arrastavel(painel: &wry::WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings9;
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    // SAFETY: interfaces COM do próprio WebView2 do wry, na thread da janela.
    unsafe {
        let _ = painel.webview().Settings().and_then(|s| s.cast::<ICoreWebView2Settings9>()).and_then(|s9| s9.SetIsNonClientRegionSupportEnabled(true));
    }
}

#[cfg(not(windows))]
fn regiao_arrastavel(_painel: &wry::WebView) {}

/// Abre a janela e roda até a pessoa sair. Só retorna se a janela não pôde ser criada (máquina sem o
/// WebView2): quem chamou decide o plano B.
pub fn executar(opcoes: Opcoes, registrar: impl FnOnce(EventLoopProxy<Sinal>)) -> Result<std::convert::Infallible, String> {
    let Opcoes { url, perfil_webview, na_bandeja, depuracao_remota, resumo, ao_sair } = opcoes;
    let laco = EventLoopBuilder::<Sinal>::with_user_event().build();
    registrar(laco.create_proxy());

    let mut construtor = WindowBuilder::new()
        .with_title(TITULO)
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1320.0, 840.0))
        .with_min_inner_size(LogicalSize::new(980.0, 620.0))
        .with_window_icon(icone_janela())
        .with_background_color(FUNDO)
        .with_visible(!na_bandeja);
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowBuilderExtWindows;
        construtor = construtor.with_undecorated_shadow(true);
    }
    let janela = construtor.build(&laco).map_err(|e| format!("não foi possível criar a janela: {e}"))?;

    let mut contexto = WebContext::new(Some(perfil_webview));
    let origem = url.clone();
    let proxy_ipc = laco.create_proxy();
    let construtor = WebViewBuilder::new_with_web_context(&mut contexto)
        .with_url(&url)
        .with_background_color(FUNDO)
        .with_devtools(cfg!(debug_assertions) || depuracao_remota.is_some())
        // a janela é do app: não navega para fora do painel
        .with_navigation_handler(move |destino| destino.starts_with(&origem))
        .with_ipc_handler(move |pedido| {
            let _ = proxy_ipc.send_event(Sinal::Ipc(pedido.body().clone()));
        });
    let painel = com_argumentos(construtor, &argumentos_navegador(depuracao_remota))
        .build(&janela)
        .map_err(|e| format!("não foi possível abrir o painel na janela (WebView2 instalado?): {e}"))?;
    regiao_arrastavel(&painel);

    let proxy = laco.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |evento| {
        let _ = proxy.send_event(Sinal::Bandeja(evento));
    }));
    let proxy = laco.create_proxy();
    MenuEvent::set_event_handler(Some(move |evento| {
        let _ = proxy.send_event(Sinal::Menu(evento));
    }));

    let item_abrir = MenuItem::new("Abrir o Motor LLM", true, None);
    let item_sair = MenuItem::new("Sair (para o motor e o gRPC)", true, None);
    let mut bandeja = None;
    let mut ao_sair = Some(ao_sair);
    let mut ultima_dica = Instant::now() - Duration::from_secs(60);

    laco.run(move |evento, _alvo, fluxo| {
        *fluxo = ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(2));
        let _ = (&painel, &contexto);
        let mostrar = || {
            janela.set_visible(true);
            janela.set_minimized(false);
            janela.set_focus();
        };
        let mut sair = false;
        if let Some(b) = &bandeja
            && ultima_dica.elapsed() >= Duration::from_secs(2)
        {
            ultima_dica = Instant::now();
            let _ = tray_icon::TrayIcon::set_tooltip(b, Some(format!("{TITULO}\n{}", resumo())));
        }
        match evento {
            Event::NewEvents(StartCause::Init) => {
                let menu = Menu::new();
                let _ = menu.append_items(&[&item_abrir, &PredefinedMenuItem::separator(), &item_sair]);
                bandeja = icone_bandeja().and_then(|icone| {
                    TrayIconBuilder::new().with_tooltip(TITULO).with_icon(icone).with_menu(Box::new(menu)).with_menu_on_left_click(false).build().ok()
                });
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if bandeja.is_some() {
                    janela.set_visible(false);
                } else {
                    sair = true;
                }
            }
            Event::UserEvent(Sinal::Mostrar) => mostrar(),
            Event::UserEvent(Sinal::Sair) => sair = true,
            Event::UserEvent(Sinal::Ipc(corpo)) => {
                let v: serde_json::Value = serde_json::from_str(&corpo).unwrap_or_default();
                if v["tipo"] == "janela" {
                    match v["acao"].as_str().unwrap_or_default() {
                        "arrastar" => {
                            let _ = janela.drag_window();
                        }
                        "redimensionar-topo" => {
                            let _ = janela.drag_resize_window(ResizeDirection::North);
                        }
                        "minimizar" => janela.set_minimized(true),
                        "maximizar" => janela.set_maximized(!janela.is_maximized()),
                        // o "X" da barra só esconde: o gRPC continua no ar (sair é pela bandeja)
                        "fechar" => {
                            if bandeja.is_some() {
                                janela.set_visible(false);
                            } else {
                                sair = true;
                            }
                        }
                        "sair" => sair = true,
                        _ => {}
                    }
                } else if v["tipo"] == "abrir"
                    && let Some(url) = v["url"].as_str().filter(|u| link_permitido(u))
                {
                    // a página de um modelo, no navegador padrão (a janela só navega dentro do painel)
                    let _ = std::process::Command::new("explorer").arg(url).spawn();
                }
            }
            Event::UserEvent(Sinal::Bandeja(TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }))
            | Event::UserEvent(Sinal::Bandeja(TrayIconEvent::DoubleClick { button: MouseButton::Left, .. })) => mostrar(),
            Event::UserEvent(Sinal::Menu(e)) => {
                if e.id == item_abrir.id() {
                    mostrar();
                } else if e.id == item_sair.id() {
                    sair = true;
                }
            }
            _ => {}
        }
        if sair {
            janela.set_visible(false);
            if let Some(f) = ao_sair.take() {
                f();
            }
            bandeja.take();
            *fluxo = ControlFlow::Exit;
        }
    });
}
