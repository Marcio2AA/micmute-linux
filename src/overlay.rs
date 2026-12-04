// Aviso "Microfone mutado" fixo num canto da tela, acima de tudo (inclusive jogos em
// tela cheia), sem pegar cliques nem foco. Usa o protocolo layer-shell do Wayland
// (COSMIC, KDE Plasma, Sway, Hyprland...) e é desenhado em software.
//
// Para gastar memória só enquanto aparece, o aviso tem uma thread e uma conexão
// Wayland próprias: elas são criadas ao mostrar e encerradas ao esconder.

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    reexports::{
        calloop::{
            channel::{self, Channel, Sender},
            EventLoop,
        },
        calloop_wayland_source::WaylandSource,
        client::{
            globals::registry_queue_init,
            protocol::{wl_output, wl_shm, wl_surface},
            Connection, QueueHandle,
        },
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::sync::atomic::{AtomicBool, Ordering};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

// Medidas em pixels lógicos (iguais às do aviso antigo em QML com o Kirigami)
const MARGIN: i32 = 18; // distância das bordas da tela
const HEIGHT: u32 = 47;
const PAD_X: f32 = 13.5;
const ICON: f32 = 22.0;
const GAP: f32 = 8.0;
const FONT_PX: f32 = 14.7;
const RADIUS: f32 = 10.0;

const TEXT: &str = "Microfone mutado";

enum Cmd {
    Corner(i32),
}

/// Controla o aviso a partir da thread principal.
#[derive(Default)]
pub struct Overlay {
    tx: Option<Sender<Cmd>>,
    corner: i32,
}

impl Overlay {
    pub fn set(&mut self, shown: bool, corner: i32) {
        match (&self.tx, shown) {
            // fechar o canal encerra a thread do aviso
            (Some(_), false) => self.tx = None,
            (None, true) => {
                let (tx, rx) = channel::channel();
                self.tx = Some(tx);
                std::thread::Builder::new()
                    .name("aviso".into())
                    .spawn(move || {
                        if let Err(e) = run(corner, rx) {
                            static AVISOU: AtomicBool = AtomicBool::new(false);
                            if !AVISOU.swap(true, Ordering::Relaxed) {
                                eprintln!("micmute: aviso na tela indisponível: {e}");
                            }
                        }
                        // devolve ao sistema a memória que o aviso usou
                        unsafe { libc::malloc_trim(0) };
                    })
                    .ok();
            }
            (Some(tx), true) if corner != self.corner => {
                let _ = tx.send(Cmd::Corner(corner));
            }
            _ => {}
        }
        self.corner = corner;
    }
}

type Erro = Box<dyn std::error::Error>;

fn run(corner: i32, rx: Channel<Cmd>) -> Result<(), Erro> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh: QueueHandle<Aviso> = queue.handle();

    let compositor = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "o compositor não tem layer-shell")?;
    let shm = Shm::bind(&globals, &qh)?;

    let art = Arte::new()?;
    let width = art.width;

    let surface = compositor.create_surface(&qh);
    // sem área de clique: o mouse "atravessa" o aviso
    let input = Region::new(&compositor)?;
    surface.set_input_region(Some(input.wl_region()));

    let layer = layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("micmute-aviso"), None);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.set_exclusive_zone(0);
    layer.set_size(width, HEIGHT);
    posicionar(&layer, corner);
    layer.commit();

    let pool = SlotPool::new((width * HEIGHT * 4) as usize, &shm)?;
    let mut aviso = Aviso {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        shm,
        pool,
        layer,
        _input: input,
        art,
        scale: 1,
        configured: false,
        exit: false,
    };

    let mut event_loop: EventLoop<Aviso> = EventLoop::try_new()?;
    WaylandSource::new(conn, queue).insert(event_loop.handle()).map_err(|e| e.error)?;
    event_loop
        .handle()
        .insert_source(rx, |ev, _, aviso: &mut Aviso| match ev {
            channel::Event::Msg(Cmd::Corner(c)) => {
                posicionar(&aviso.layer, c);
                aviso.layer.commit();
            }
            channel::Event::Closed => aviso.exit = true,
        })
        .map_err(|e| e.error)?;

    while !aviso.exit {
        event_loop.dispatch(None, &mut aviso)?;
    }
    Ok(())
}

/// 0 inf. dir., 1 inf. esq., 2 sup. dir., 3 sup. esq.
fn posicionar(layer: &LayerSurface, corner: i32) {
    let right = corner == 0 || corner == 2;
    let bottom = corner == 0 || corner == 1;
    let v = if bottom { Anchor::BOTTOM } else { Anchor::TOP };
    let h = if right { Anchor::RIGHT } else { Anchor::LEFT };
    layer.set_anchor(v | h);
    let m = |on: bool| if on { MARGIN } else { 0 };
    layer.set_margin(m(!bottom), m(right), m(bottom), m(!right));
}

struct Aviso {
    registry_state: RegistryState,
    output_state: OutputState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    _input: Region,
    art: Arte,
    scale: i32,
    configured: bool,
    exit: bool,
}

impl Aviso {
    fn draw(&mut self) {
        let s = self.scale.max(1);
        let (w, h) = (self.art.width as i32 * s, HEIGHT as i32 * s);
        let Some(pixmap) = self.art.render(s as f32) else { return };
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        // tiny-skia: RGBA pré-multiplicado -> Wayland ARGB8888 (bytes B, G, R, A)
        for (dst, src) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
            *dst = [src[2], src[1], src[0], src[3]];
        }
        let surface = self.layer.wl_surface();
        surface.set_buffer_scale(s);
        surface.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surface).is_ok() {
            self.layer.commit();
        }
    }
}

// ---------------------------------------------------------------------------
// Desenho

struct Arte {
    font: FontVec,
    /// largura total em pixels lógicos
    width: u32,
    text_width: f32,
}

/// Fonte sem serifa em negrito do sistema (pelo fontconfig).
fn fonte() -> Result<FontVec, Erro> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "sans-serif:bold"])
        .output();
    let mut caminhos: Vec<String> = vec![];
    if let Ok(o) = out {
        caminhos.push(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    caminhos.extend(
        [
            "/run/current-system/sw/share/X11/fonts/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        ]
        .map(String::from),
    );
    for c in caminhos.iter().filter(|c| !c.is_empty()) {
        if let Ok(data) = std::fs::read(c) {
            if let Ok(f) = FontVec::try_from_vec(data) {
                return Ok(f);
            }
        }
    }
    Err("nenhuma fonte encontrada (fc-match)".into())
}

impl Arte {
    fn new() -> Result<Arte, Erro> {
        let font = fonte()?;
        let text_width = Self::measure(&font, FONT_PX);
        let width = (PAD_X * 2.0 + ICON + GAP + text_width).ceil() as u32;
        Ok(Arte { font, width, text_width })
    }

    /// Escala do ab_glyph para um tamanho de fonte em pixels por "em".
    fn scale(font: &FontVec, px: f32) -> PxScale {
        let upem = font.units_per_em().unwrap_or(1000.0);
        PxScale::from(px * font.height_unscaled() / upem)
    }

    fn measure(font: &FontVec, px: f32) -> f32 {
        let sf = font.as_scaled(Self::scale(font, px));
        let mut w = 0.0;
        let mut prev = None;
        for c in TEXT.chars() {
            let id = sf.glyph_id(c);
            if let Some(p) = prev {
                w += sf.kern(p, id);
            }
            w += sf.h_advance(id);
            prev = Some(id);
        }
        w
    }

    fn render(&self, s: f32) -> Option<Pixmap> {
        let (w, h) = (self.width as f32 * s, HEIGHT as f32 * s);
        let mut pm = Pixmap::new(w as u32, h as u32)?;
        let mut paint = Paint { anti_alias: true, ..Default::default() };

        // fundo escuro com borda vermelha
        let fundo = rounded_rect(0.5 * s, 0.5 * s, w - s, h - s, RADIUS * s)?;
        paint.set_color(Color::from_rgba8(28, 28, 31, 230));
        pm.fill_path(&fundo, &paint, FillRule::Winding, Transform::identity(), None);
        paint.set_color(Color::from_rgba8(217, 69, 84, 230));
        let borda = Stroke { width: s, ..Default::default() };
        pm.stroke_path(&fundo, &paint, &borda, Transform::identity(), None);

        // ícone do microfone cortado
        let x0 = (w - (ICON + GAP + self.text_width) * s) / 2.0;
        let y0 = (h - ICON * s) / 2.0;
        self.icone(&mut pm, x0, y0, s);

        // texto
        let sf = self.font.as_scaled(Self::scale(&self.font, FONT_PX * s));
        let baseline = ((h + sf.ascent() + sf.descent()) / 2.0).round();
        let mut x = x0 + (ICON + GAP) * s;
        let mut prev = None;
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let data = pm.data_mut();
        for c in TEXT.chars() {
            let id = sf.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            let glyph = id.with_scale_and_position(sf.scale(), ab_glyph::point(x, baseline));
            if let Some(og) = self.font.outline_glyph(glyph) {
                let b = og.px_bounds();
                og.draw(|gx, gy, cov| {
                    let (px_x, px_y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if px_x < 0 || px_y < 0 || px_x >= pw || px_y >= ph {
                        return;
                    }
                    let a = (cov.clamp(0.0, 1.0) * 255.0).round() as u32;
                    // branco por cima (pré-multiplicado)
                    let i = ((px_y * pw + px_x) * 4) as usize;
                    for k in 0..4 {
                        let d = data[i + k] as u32;
                        data[i + k] = (a + d * (255 - a) / 255).min(255) as u8;
                    }
                });
            }
            x += sf.h_advance(id);
            prev = Some(id);
        }
        Some(pm)
    }

    /// Microfone com um risco por cima, na cor #ed5565 (como o ícone mic-off).
    fn icone(&self, pm: &mut Pixmap, x0: f32, y0: f32, s: f32) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(Color::from_rgba8(0xed, 0x55, 0x65, 255));
        let p = |x: f32, y: f32| (x0 + x * s, y0 + y * s);
        let traco = Stroke { width: 1.8 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };

        // cápsula
        if let Some(caps) = rounded_rect(p(7.5, 2.0).0, p(7.5, 2.0).1, 7.0 * s, 11.0 * s, 3.5 * s) {
            pm.fill_path(&caps, &paint, FillRule::Winding, Transform::identity(), None);
        }
        // suporte em "U", haste e base
        let mut pb = PathBuilder::new();
        let (a, b) = (p(4.5, 10.0), p(17.5, 10.0));
        pb.move_to(a.0, a.1);
        let c1 = p(4.5, 17.5);
        let c2 = p(17.5, 17.5);
        pb.cubic_to(c1.0, c1.1, c2.0, c2.1, b.0, b.1);
        let (t, u) = (p(11.0, 15.8), p(11.0, 19.5));
        pb.move_to(t.0, t.1);
        pb.line_to(u.0, u.1);
        let (l, r) = (p(7.5, 19.5), p(14.5, 19.5));
        pb.move_to(l.0, l.1);
        pb.line_to(r.0, r.1);
        if let Some(path) = pb.finish() {
            pm.stroke_path(&path, &paint, &traco, Transform::identity(), None);
        }
        // risco: primeiro um contorno da cor do fundo, para "cortar" o microfone
        let mut pb = PathBuilder::new();
        let (a, b) = (p(3.0, 3.0), p(19.0, 19.0));
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        if let Some(path) = pb.finish() {
            let mut fundo = paint.clone();
            fundo.set_color(Color::from_rgba8(28, 28, 31, 255));
            let largo = Stroke { width: 4.2 * s, ..traco.clone() };
            pm.stroke_path(&path, &fundo, &largo, Transform::identity(), None);
            pm.stroke_path(&path, &paint, &traco, Transform::identity(), None);
        }
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = r * 0.552_284_8; // aproximação de quarto de círculo por cúbica
    let (x1, y1) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------------------
// Ligações com o smithay-client-toolkit

impl CompositorHandler for Aviso {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, new: i32) {
        if new != self.scale {
            self.scale = new;
            if self.configured {
                self.draw();
            }
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for Aviso {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for Aviso {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, _: LayerSurfaceConfigure, _: u32) {
        self.configured = true;
        self.draw();
    }
}

impl ShmHandler for Aviso {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(Aviso);

impl ProvidesRegistryState for Aviso {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}

smithay_client_toolkit::delegate_dispatch2!(Aviso);
