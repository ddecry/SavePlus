//! Vidro: copia o que já foi pintado atrás de um painel, desfoca em duas passadas leves (1/4 de resolução)
//! e devolve com brilho fino na borda.
//!
//! Usa textura `RGBA8` reaproveitada sem `glGenerateMipmap` nem realocações durante animações, mantendo o
//! efeito liso, idêntico e leve no Windows e no Mac. Se a placa de vídeo não aceitar, vira cor lisa translúcida.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, InnerResponse, Layout, Margin, Painter, Rect, Shape, Ui,
};
use eframe::egui_glow::{CallbackFn, ShaderVersion};
use eframe::glow::{self, HasContext};

/// Margem extra copiada em volta do painel para o desfoque nunca puxar borda preta.
const FOLGA: f32 = 28.0;
/// Múltiplo de crescimento da textura de rascunho, evitando realocar durante animações.
const BLOCO: i32 = 256;

const VERTICES: &str = "
void main() {
    vec2 p = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

/// Reduz o trecho copiado para 1/4 da resolução com média exata de 4x4 pixels (zero cintilação sobre texto).
const BAIXAR: &str = "
uniform sampler2D u_tex;
uniform vec2 u_destino;
uniform vec2 u_uv_ativo;
uniform vec2 u_texel;
uniform vec2 u_lim_min;
uniform vec2 u_lim_max;
out vec4 cor;

void main() {
    vec2 uv = (gl_FragCoord.xy / u_destino) * u_uv_ativo;
    vec3 c = texture(u_tex, clamp(uv + vec2(-u_texel.x, -u_texel.y), u_lim_min, u_lim_max)).rgb;
    c += texture(u_tex, clamp(uv + vec2( u_texel.x, -u_texel.y), u_lim_min, u_lim_max)).rgb;
    c += texture(u_tex, clamp(uv + vec2(-u_texel.x,  u_texel.y), u_lim_min, u_lim_max)).rgb;
    c += texture(u_tex, clamp(uv + vec2( u_texel.x,  u_texel.y), u_lim_min, u_lim_max)).rgb;
    cor = vec4(c * 0.25, 1.0);
}
";

/// Gaussiana separável de 9 amostras em apenas 5 leituras bilineares: desfoque perfeitamente liso e muito leve.
const DESFOCAR: &str = "
uniform sampler2D u_tex;
uniform vec2 u_inv_cap;
uniform vec2 u_passo;
uniform vec2 u_lim_min;
uniform vec2 u_lim_max;
out vec4 cor;

void main() {
    vec2 uv = gl_FragCoord.xy * u_inv_cap;
    vec3 c = texture(u_tex, clamp(uv, u_lim_min, u_lim_max)).rgb * 0.22702703;
    vec2 d1 = u_passo * 1.38461538;
    vec2 d2 = u_passo * 3.23076923;
    c += texture(u_tex, clamp(uv + d1, u_lim_min, u_lim_max)).rgb * 0.31621622;
    c += texture(u_tex, clamp(uv - d1, u_lim_min, u_lim_max)).rgb * 0.31621622;
    c += texture(u_tex, clamp(uv + d2, u_lim_min, u_lim_max)).rgb * 0.07027027;
    c += texture(u_tex, clamp(uv - d2, u_lim_min, u_lim_max)).rgb * 0.07027027;
    cor = vec4(c, 1.0);
}
";

/// Compõe o vidro final sobre a tela com apenas 1 leitura da textura já desfocada.
const COMPOR: &str = "
uniform sampler2D u_atras;
uniform vec4 u_copia;    // canto e tamanho do trecho copiado, em pixels
uniform vec4 u_painel;   // centro e metade do tamanho, em pixels
uniform vec2 u_uv_ativo; // fração usada da textura desfocada
uniform vec2 u_lim_min;
uniform vec2 u_lim_max;
uniform vec4 u_tinta;
uniform float u_raio;
uniform float u_escala;
uniform float u_opacidade;
uniform float u_cor;     // de 0, em tons de cinza, a 1, com as cores de trás
uniform float u_fio;
uniform float u_claro;   // 1 no modo claro, 0 nos temas escuros
out vec4 cor;

float distancia(vec2 p) {
    vec2 q = abs(p) - u_painel.zw + u_raio;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - u_raio;
}

void main() {
    vec2 p = gl_FragCoord.xy - u_painel.xy;
    float d = distancia(p);
    float dentro = clamp(0.5 - d, 0.0, 1.0);
    if (dentro <= 0.0) discard;

    vec2 frac = (gl_FragCoord.xy - u_copia.xy) / u_copia.zw;
    vec2 uv = clamp(frac * u_uv_ativo, u_lim_min, u_lim_max);
    vec3 c = texture(u_atras, uv).rgb;

    // Nos temas escuros, amortece picos de branco puro (como letras por trás do vidro) sem apagar as cores da arte.
    float pico = max(max(c.r, c.g), c.b);
    c = mix(c / (1.0 + 0.30 * pico), c, u_claro);
    float luz = dot(c, vec3(0.2126, 0.7152, 0.0722));
    float sat = mix(1.12, 1.16, u_claro);
    c = mix(vec3(luz), c, u_cor * sat);
    c = clamp(c, 0.0, 1.0);
    c = mix(c, u_tinta.rgb, u_tinta.a);

    // Fio fino e plano na borda, sem relevo nem lente 3D.
    float fio = smoothstep(-1.4 * u_escala, -0.35 * u_escala, d);
    float altura = clamp(p.y / max(u_painel.w, 1.0) * 0.5 + 0.5, 0.0, 1.0);
    float luz_borda = fio * u_fio * mix(1.0, 0.4 + 0.6 * altura, step(0.01, u_cor));
    vec3 no_escuro = c + vec3(luz_borda);
    vec3 no_claro = mix(c, vec3(1.0), fio * 0.42);
    float borda_ext = smoothstep(-0.9 * u_escala, 0.0, d);
    no_claro = mix(no_claro, vec3(0.55, 0.58, 0.64), borda_ext * 0.22);
    c = mix(no_escuro, no_claro, u_claro);

    // Um grão leve evita faixas nos degradês escuros.
    c += (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5) / 255.0;
    float a = dentro * u_opacidade;
    cor = vec4(clamp(c, 0.0, 1.0) * a, a);
}
";

struct LocBaixar {
    tex: Option<glow::UniformLocation>,
    destino: Option<glow::UniformLocation>,
    uv_ativo: Option<glow::UniformLocation>,
    texel: Option<glow::UniformLocation>,
    lim_min: Option<glow::UniformLocation>,
    lim_max: Option<glow::UniformLocation>,
}

struct LocDesfocar {
    tex: Option<glow::UniformLocation>,
    inv_cap: Option<glow::UniformLocation>,
    passo: Option<glow::UniformLocation>,
    lim_min: Option<glow::UniformLocation>,
    lim_max: Option<glow::UniformLocation>,
}

struct LocCompor {
    atras: Option<glow::UniformLocation>,
    copia: Option<glow::UniformLocation>,
    painel: Option<glow::UniformLocation>,
    uv_ativo: Option<glow::UniformLocation>,
    lim_min: Option<glow::UniformLocation>,
    lim_max: Option<glow::UniformLocation>,
    tinta: Option<glow::UniformLocation>,
    raio: Option<glow::UniformLocation>,
    escala: Option<glow::UniformLocation>,
    opacidade: Option<glow::UniformLocation>,
    cor: Option<glow::UniformLocation>,
    fio: Option<glow::UniformLocation>,
    claro: Option<glow::UniformLocation>,
}

/// Texturas e FBOs reaproveitados entre todos os painéis (zero realocação durante animações).
struct Recursos {
    cap: [i32; 2],
    bcap: [i32; 2],
    origem: glow::Texture,
    meio_tex: glow::Texture,
    meio_fbo: glow::Framebuffer,
    borrao_tex: glow::Texture,
    borrao_fbo: glow::Framebuffer,
}

impl Recursos {
    unsafe fn apagar(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.meio_fbo);
            gl.delete_framebuffer(self.borrao_fbo);
            gl.delete_texture(self.origem);
            gl.delete_texture(self.meio_tex);
            gl.delete_texture(self.borrao_tex);
        }
    }
}

struct Programa {
    prog_baixar: glow::Program,
    loc_baixar: LocBaixar,
    prog_desfocar: glow::Program,
    loc_desfocar: LocDesfocar,
    prog_compor: glow::Program,
    loc_compor: LocCompor,
    vertices: glow::VertexArray,
    recursos: Mutex<Option<Recursos>>,
}

/// Sem desfoque: os painéis viram uma cor lisa.
static SIMPLES: AtomicBool = AtomicBool::new(false);
/// Se o driver recusar FBO em tempo de execução, cai automaticamente para o modo simples sem erros.
static FALHOU_FBO: AtomicBool = AtomicBool::new(false);

/// Troca o vidro por cores lisas, para não gastar a placa de vídeo.
pub fn simplificar(sim: bool) {
    SIMPLES.store(sim, Ordering::Relaxed);
}

/// Libera imediatamente as texturas e FBOs de vídeo do vidro (usado no modo jogo e ao minimizar).
pub fn limpar(gl: Option<&Arc<glow::Context>>) {
    let (Some(gl), Some(Some(programa))) = (gl, PROGRAMA.get()) else { return };
    if let Ok(mut recursos) = programa.recursos.lock()
        && let Some(r) = recursos.take()
    {
        unsafe { r.apagar(gl) };
    }
}

static PROGRAMA: OnceLock<Option<Programa>> = OnceLock::new();

/// Prepara o vidro na placa de vídeo. Chamado uma vez, na abertura do app.
pub fn preparar(gl: Option<&Arc<glow::Context>>) {
    let programa = gl.and_then(|gl| match unsafe { montar(gl) } {
        Ok(p) => Some(p),
        Err(erro) => {
            eprintln!("Sem efeito de vidro: {erro}");
            None
        }
    });
    let _ = PROGRAMA.set(programa);
}

unsafe fn compilar_programa(gl: &glow::Context, inicio: &str, fragmento: &str) -> Result<glow::Program, String> {
    unsafe {
        let programa = gl.create_program()?;
        for (tipo, texto) in [(glow::VERTEX_SHADER, VERTICES), (glow::FRAGMENT_SHADER, fragmento)] {
            let parte = gl.create_shader(tipo)?;
            gl.shader_source(parte, &format!("{inicio}{texto}"));
            gl.compile_shader(parte);
            if !gl.get_shader_compile_status(parte) {
                let erro = gl.get_shader_info_log(parte);
                gl.delete_shader(parte);
                gl.delete_program(programa);
                return Err(erro);
            }
            gl.attach_shader(programa, parte);
            gl.delete_shader(parte);
        }
        gl.link_program(programa);
        if !gl.get_program_link_status(programa) {
            let erro = gl.get_program_info_log(programa);
            gl.delete_program(programa);
            return Err(erro);
        }
        Ok(programa)
    }
}

unsafe fn montar(gl: &glow::Context) -> Result<Programa, String> {
    let versao = ShaderVersion::get(gl);
    if !versao.is_new_shader_interface() {
        return Err("a placa de vídeo é antiga".into());
    }
    let inicio = format!("{}precision highp float;\n", versao.version_declaration());
    unsafe {
        let prog_baixar = compilar_programa(gl, &inicio, BAIXAR)?;
        let prog_desfocar = compilar_programa(gl, &inicio, DESFOCAR)?;
        let prog_compor = compilar_programa(gl, &inicio, COMPOR)?;

        let loc = |p, nome| gl.get_uniform_location(p, nome);
        let loc_baixar = LocBaixar {
            tex: loc(prog_baixar, "u_tex"),
            destino: loc(prog_baixar, "u_destino"),
            uv_ativo: loc(prog_baixar, "u_uv_ativo"),
            texel: loc(prog_baixar, "u_texel"),
            lim_min: loc(prog_baixar, "u_lim_min"),
            lim_max: loc(prog_baixar, "u_lim_max"),
        };
        let loc_desfocar = LocDesfocar {
            tex: loc(prog_desfocar, "u_tex"),
            inv_cap: loc(prog_desfocar, "u_inv_cap"),
            passo: loc(prog_desfocar, "u_passo"),
            lim_min: loc(prog_desfocar, "u_lim_min"),
            lim_max: loc(prog_desfocar, "u_lim_max"),
        };
        let loc_compor = LocCompor {
            atras: loc(prog_compor, "u_atras"),
            copia: loc(prog_compor, "u_copia"),
            painel: loc(prog_compor, "u_painel"),
            uv_ativo: loc(prog_compor, "u_uv_ativo"),
            lim_min: loc(prog_compor, "u_lim_min"),
            lim_max: loc(prog_compor, "u_lim_max"),
            tinta: loc(prog_compor, "u_tinta"),
            raio: loc(prog_compor, "u_raio"),
            escala: loc(prog_compor, "u_escala"),
            opacidade: loc(prog_compor, "u_opacidade"),
            cor: loc(prog_compor, "u_cor"),
            fio: loc(prog_compor, "u_fio"),
            claro: loc(prog_compor, "u_claro"),
        };
        Ok(Programa {
            prog_baixar,
            loc_baixar,
            prog_desfocar,
            loc_desfocar,
            prog_compor,
            loc_compor,
            vertices: gl.create_vertex_array()?,
            recursos: Mutex::default(),
        })
    }
}

unsafe fn criar_textura_rgba8(gl: &glow::Context, w: i32, h: i32) -> Option<glow::Texture> {
    unsafe {
        let tex = gl.create_texture().ok()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        for (qual, valor) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, qual, valor as i32);
        }
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w,
            h,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        Some(tex)
    }
}

unsafe fn criar_fbo(gl: &glow::Context, tex: glow::Texture) -> Option<glow::Framebuffer> {
    unsafe {
        let fbo = gl.create_framebuffer().ok()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            gl.delete_framebuffer(fbo);
            return None;
        }
        Some(fbo)
    }
}

fn arredondar_bloco(n: i32) -> i32 {
    ((n + BLOCO - 1) / BLOCO).max(1) * BLOCO
}

impl Programa {
    /// Garante que as texturas de rascunho comportam `[l, a]` sem realocar quando o painel diminui ou anima.
    unsafe fn preparar_recursos(
        &self,
        gl: &glow::Context,
        l: i32,
        a: i32,
        fbo_anterior: Option<glow::Framebuffer>,
    ) -> Option<std::sync::MutexGuard<'_, Option<Recursos>>> {
        let mut guarda = self.recursos.lock().ok()?;
        let precisa = match guarda.as_ref() {
            Some(r) => l > r.cap[0] || a > r.cap[1],
            None => true,
        };
        if precisa {
            let cap_w = arredondar_bloco(l.max(guarda.as_ref().map_or(0, |r| r.cap[0])));
            let cap_h = arredondar_bloco(a.max(guarda.as_ref().map_or(0, |r| r.cap[1])));
            let bcap_w = ((cap_w + 3) / 4).max(1);
            let bcap_h = ((cap_h + 3) / 4).max(1);
            if let Some(velho) = guarda.take() {
                unsafe { velho.apagar(gl) };
            }
            unsafe {
                let Some(origem) = criar_textura_rgba8(gl, cap_w, cap_h) else {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
                    FALHOU_FBO.store(true, Ordering::Relaxed);
                    return None;
                };
                let Some(meio_tex) = criar_textura_rgba8(gl, bcap_w, bcap_h) else {
                    gl.delete_texture(origem);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
                    FALHOU_FBO.store(true, Ordering::Relaxed);
                    return None;
                };
                let Some(borrao_tex) = criar_textura_rgba8(gl, bcap_w, bcap_h) else {
                    gl.delete_texture(origem);
                    gl.delete_texture(meio_tex);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
                    FALHOU_FBO.store(true, Ordering::Relaxed);
                    return None;
                };
                let Some(meio_fbo) = criar_fbo(gl, meio_tex) else {
                    gl.delete_texture(origem);
                    gl.delete_texture(meio_tex);
                    gl.delete_texture(borrao_tex);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
                    FALHOU_FBO.store(true, Ordering::Relaxed);
                    return None;
                };
                let Some(borrao_fbo) = criar_fbo(gl, borrao_tex) else {
                    gl.delete_framebuffer(meio_fbo);
                    gl.delete_texture(origem);
                    gl.delete_texture(meio_tex);
                    gl.delete_texture(borrao_tex);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
                    FALHOU_FBO.store(true, Ordering::Relaxed);
                    return None;
                };
                gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
                *guarda = Some(Recursos {
                    cap: [cap_w, cap_h],
                    bcap: [bcap_w, bcap_h],
                    origem,
                    meio_tex,
                    meio_fbo,
                    borrao_tex,
                    borrao_fbo,
                });
            }
        }
        Some(guarda)
    }

    unsafe fn pintar(&self, gl: &glow::Context, info: &egui::PaintCallbackInfo, area: Rect, v: Vidro, opacidade: f32) {
        if opacidade <= 0.004 || FALHOU_FBO.load(Ordering::Relaxed) {
            return;
        }
        let escala = info.pixels_per_point;
        let [largura, altura] = info.screen_size_px.map(|n| n as f32);
        let [larg_i, alt_i] = info.screen_size_px.map(|n| n as i32);
        // O OpenGL conta a altura de baixo para cima.
        let baixo = altura - area.bottom() * escala;
        let folga = (FOLGA * escala).ceil();
        let x0 = (area.left() * escala - folga).floor().clamp(0.0, largura) as i32;
        let y0 = (baixo - folga).floor().clamp(0.0, altura) as i32;
        let x1 = (area.right() * escala + folga).ceil().clamp(0.0, largura) as i32;
        let y1 = (baixo + area.height() * escala + folga).ceil().clamp(0.0, altura) as i32;
        let (l, a) = ((x1 - x0).min(larg_i - x0), (y1 - y0).min(alt_i - y0));
        if l < 2 || a < 2 {
            return;
        }
        let bw = ((l + 3) / 4).max(1);
        let bh = ((a + 3) / 4).max(1);
        let tinta = v.tinta.to_normalized_gamma_f32();

        unsafe {
            let fbo_anterior = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let Some(guarda) = self.preparar_recursos(gl, l, a, fbo_anterior) else {
                return;
            };
            let Some(rec) = guarda.as_ref() else {
                return;
            };

            gl.active_texture(glow::TEXTURE0);
            // 1) Copia o trecho exato de trás do painel para `origem` (RGBA8, zero mipmap).
            gl.bind_texture(glow::TEXTURE_2D, Some(rec.origem));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x0, y0, l, a);

            // Desliga scissor e blend durante as passadas internas no FBO de 1/4 de resolução.
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.vertices));

            let (cap_w, cap_h) = (rec.cap[0] as f32, rec.cap[1] as f32);
            let (bcap_w, bcap_h) = (rec.bcap[0] as f32, rec.bcap[1] as f32);
            let (lf, af) = (l as f32, a as f32);
            let (bwf, bhf) = (bw as f32, bh as f32);

            // 2) Redução 4x4 com média exata (origem -> meio_fbo).
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(rec.meio_fbo));
            gl.viewport(0, 0, bw, bh);
            gl.use_program(Some(self.prog_baixar));
            gl.uniform_1_i32(self.loc_baixar.tex.as_ref(), 0);
            gl.uniform_2_f32(self.loc_baixar.destino.as_ref(), bwf, bhf);
            gl.uniform_2_f32(self.loc_baixar.uv_ativo.as_ref(), lf / cap_w, af / cap_h);
            gl.uniform_2_f32(self.loc_baixar.texel.as_ref(), 1.0 / cap_w, 1.0 / cap_h);
            gl.uniform_2_f32(self.loc_baixar.lim_min.as_ref(), 0.5 / cap_w, 0.5 / cap_h);
            gl.uniform_2_f32(self.loc_baixar.lim_max.as_ref(), (lf - 0.5).max(0.5) / cap_w, (af - 0.5).max(0.5) / cap_h);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);

            // Sempre passo exato de 1 texel para a Gaussiana bilinear nunca pular amostras nem criar
            // grade/faixas sobre textos. O raio acompanha a escala do monitor repetindo passadas lisas.
            let passadas = if escala >= 1.75 {
                5
            } else if escala >= 1.25 {
                3
            } else {
                2
            };
            let blim_min = [0.5 / bcap_w, 0.5 / bcap_h];
            let blim_max = [(bwf - 0.5).max(0.5) / bcap_w, (bhf - 0.5).max(0.5) / bcap_h];

            // 3) Desfoque Gaussiano separável com passo unitário (meio_tex <-> borrao_fbo).
            gl.use_program(Some(self.prog_desfocar));
            gl.uniform_1_i32(self.loc_desfocar.tex.as_ref(), 0);
            gl.uniform_2_f32(self.loc_desfocar.inv_cap.as_ref(), 1.0 / bcap_w, 1.0 / bcap_h);
            gl.uniform_2_f32(self.loc_desfocar.lim_min.as_ref(), blim_min[0], blim_min[1]);
            gl.uniform_2_f32(self.loc_desfocar.lim_max.as_ref(), blim_max[0], blim_max[1]);
            for _ in 0..passadas {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(rec.borrao_fbo));
                gl.bind_texture(glow::TEXTURE_2D, Some(rec.meio_tex));
                gl.uniform_2_f32(self.loc_desfocar.passo.as_ref(), 1.0 / bcap_w, 0.0);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);

                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(rec.meio_fbo));
                gl.bind_texture(glow::TEXTURE_2D, Some(rec.borrao_tex));
                gl.uniform_2_f32(self.loc_desfocar.passo.as_ref(), 0.0, 1.0 / bcap_h);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }

            // 5) Composição final na tela (meio_tex -> FBO da janela), restaurando scissor e blend do egui.
            gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_anterior);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            gl.viewport(0, 0, larg_i, alt_i);
            gl.bind_texture(glow::TEXTURE_2D, Some(rec.meio_tex));
            gl.use_program(Some(self.prog_compor));
            let centro = area.center();
            gl.uniform_1_i32(self.loc_compor.atras.as_ref(), 0);
            gl.uniform_4_f32(self.loc_compor.copia.as_ref(), x0 as f32, y0 as f32, lf, af);
            gl.uniform_4_f32(
                self.loc_compor.painel.as_ref(),
                centro.x * escala,
                altura - centro.y * escala,
                area.width() * escala / 2.0,
                area.height() * escala / 2.0,
            );
            gl.uniform_2_f32(self.loc_compor.uv_ativo.as_ref(), bwf / bcap_w, bhf / bcap_h);
            gl.uniform_2_f32(self.loc_compor.lim_min.as_ref(), blim_min[0], blim_min[1]);
            gl.uniform_2_f32(self.loc_compor.lim_max.as_ref(), blim_max[0], blim_max[1]);
            gl.uniform_4_f32(self.loc_compor.tinta.as_ref(), tinta[0], tinta[1], tinta[2], v.forca);
            gl.uniform_1_f32(self.loc_compor.raio.as_ref(), v.raio.min(area.height() / 2.0) * escala);
            gl.uniform_1_f32(self.loc_compor.escala.as_ref(), escala);
            gl.uniform_1_f32(self.loc_compor.opacidade.as_ref(), opacidade);
            gl.uniform_1_f32(self.loc_compor.cor.as_ref(), v.cor);
            gl.uniform_1_f32(self.loc_compor.fio.as_ref(), v.fio);
            gl.uniform_1_f32(self.loc_compor.claro.as_ref(), f32::from(v.claro));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);

            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }
}

/// Aparência de um painel de vidro.
#[derive(Clone, Copy)]
pub struct Vidro {
    pub raio: f32,
    /// Cor misturada ao que está atrás.
    pub tinta: Color32,
    /// De 0, só o desfoque, a 1, só a cor.
    pub forca: f32,
    /// Quanto das cores de trás passa pelo vidro. Em 0, só tons de cinza.
    pub cor: f32,
    /// Brilho da borda.
    pub fio: f32,
    /// Modo claro: vidro fosco luminoso com borda suave.
    pub claro: bool,
}

impl Vidro {
    /// Painéis com texto: janelas e listas.
    pub fn painel(raio: f32) -> Self {
        let p = crate::style::paleta();
        if p.modo_claro {
            Self { raio, tinta: p.vidro_painel, forca: 0.54, cor: 0.92, fio: 0.24, claro: true }
        } else {
            Self { raio, tinta: p.vidro_painel, forca: 0.64, cor: 0.78, fio: 0.16, claro: false }
        }
    }

    /// Vidro translúcido que puxa as cores da imagem de trás, como na barra lateral e no Início.
    pub fn liquido(raio: f32) -> Self {
        let p = crate::style::paleta();
        if p.modo_claro {
            Self { raio, tinta: p.vidro_liquido, forca: 0.54, cor: 0.96, fio: 0.30, claro: true }
        } else {
            Self { raio, tinta: p.vidro_liquido, forca: 0.44, cor: 0.95, fio: 0.24, claro: false }
        }
    }

    /// O painel da tela de entrada, mais transparente e com as cores das capas de trás.
    pub const fn entrada(raio: f32) -> Self {
        Self { raio, tinta: Color32::from_rgb(38, 38, 44), forca: 0.38, cor: 1.0, fio: 0.28, claro: false }
    }

    /// Botões por cima de imagens, claros nos temas claros e escuros nos outros.
    pub fn claro(raio: f32, h: f32) -> Self {
        let p = crate::style::paleta();
        if p.modo_claro {
            return Self { raio, tinta: p.vidro_painel, forca: 0.66 + 0.16 * h, cor: 0.9, fio: 0.30, claro: true };
        }
        Self { raio, tinta: Color32::from_rgb(34, 36, 44), forca: 0.40 + 0.12 * h, cor: 0.90, fio: 0.18 + 0.10 * h, claro: false }
    }

    /// Forma que pinta o vidro em `area`, por cima do que veio antes dela.
    pub fn forma(self, pintor: &Painter, area: Rect) -> Shape {
        let opacidade = pintor.opacity();
        if opacidade <= 0.004 {
            return Shape::Noop;
        }
        if SIMPLES.load(Ordering::Relaxed)
            || FALHOU_FBO.load(Ordering::Relaxed)
            || PROGRAMA.get().is_none_or(Option::is_none)
        {
            let cor = estampar(self).gamma_multiply(opacidade);
            let caixa = egui::epaint::RectShape::filled(area, CornerRadius::same(self.raio as u8), cor);
            return caixa.into();
        }
        let pintar = move |info: egui::PaintCallbackInfo, p: &eframe::egui_glow::Painter| {
            if let Some(Some(programa)) = PROGRAMA.get() {
                unsafe { programa.pintar(p.gl(), &info, area, self, opacidade) };
            }
        };
        Shape::Callback(egui::PaintCallback { rect: area, callback: Arc::new(CallbackFn::new(pintar)) })
    }

    pub fn pintar(self, pintor: &Painter, area: Rect) {
        pintor.add(self.forma(pintor, area));
    }

    /// Caixa de vidro em volta de um conteúdo, com sombra suave que não suja o vidro.
    pub fn caixa<R>(self, ui: &mut Ui, margem: Margin, conteudo: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let pintor = ui.painter().clone();
        let (sombra, fundo) = (pintor.add(Shape::Noop), pintor.add(Shape::Noop));
        let resposta = Frame::new().inner_margin(margem).show(ui, conteudo);
        let area = resposta.response.rect;
        // Sombra bem sutil atrás de vidro translúcido para não escurecer/borrar o interior do vidro.
        let forca_sombra = if self.claro { 16 } else if self.forca < 0.6 { 24 } else { 42 };
        pintor.set(sombra, crate::library_page::sombra_com_raio(area, self.raio as u8, 22, forca_sombra));
        pintor.set(fundo, self.forma(&pintor, area));
        resposta
    }
}

/// Cor lisa usada quando a placa de vídeo não faz o vidro ou no modo leve.
fn estampar(v: Vidro) -> Color32 {
    let [r, g, b, _] = v.tinta.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, if v.forca < 0.55 { 196 } else { 234 })
}

/// Cartão translúcido leve dentro de uma página. O fundo já é desfocado, então não precisa rodar shader.
pub fn cartao<R>(ui: &mut Ui, conteudo: impl FnOnce(&mut Ui) -> R) -> R {
    let p = crate::style::paleta();
    let resposta = Frame::new().fill(p.cartao).corner_radius(20).inner_margin(20).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Dentro de colunas, o egui justifica o texto e abre buracos entre as palavras.
        ui.with_layout(Layout::top_down(Align::Min), conteudo).inner
    });
    let fio = egui::Stroke::new(1.0, p.linha);
    ui.painter().rect_stroke(resposta.response.rect, CornerRadius::same(20), fio, egui::StrokeKind::Inside);
    resposta.inner
}
