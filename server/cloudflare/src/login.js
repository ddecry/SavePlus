// Entrada pelo Discord, Google, GitHub e Steam, e a ligação do app à conta.
//
// O app pede um código, a pessoa entra no navegador e confirma que o código da tela é o mesmo,
// e o app recebe uma chave só dele. Nenhum segredo vai dentro do app. Dos serviços, ficam
// guardados só o código da pessoa e o apelido. As páginas não usam JavaScript.

import { HEX64, NOME, ligarChave, resumo } from "./keys.js";
import { apagarConta } from "./backups.js";
import { LINGUAS, escolherLingua } from "./languages.js";
import { LOGOS } from "./logos.js";
import { ARQUIVOS, NOME_DESENHADO } from "./logo.js";

const DIA = 86400;
const IDA = 900;
const PEDIDO = 600;
const SESSAO = 7 * DIA;
/** Sem 0, O, 1, I e L, que se confundem. */
const LETRAS = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const OPENID = "http://specs.openid.net/auth/2.0";
const STEAM = "https://steamcommunity.com/openid/login";

const SERVICOS = {
  discord: {
    nome: "Discord",
    autorizar: "https://discord.com/oauth2/authorize",
    trocar: "https://discord.com/api/oauth2/token",
    perfil: "https://discord.com/api/users/@me",
    escopo: "identify",
    // O ID do Discord traz o momento em que a conta foi criada.
    ler: (p) => ({
      externo: p.id,
      apelido: p.username,
      foto: p.avatar ? `https://cdn.discordapp.com/avatars/${p.id}/${p.avatar}.png?size=128` : "",
      nascida: Number(BigInt(p.id) >> 22n) / 1000 + 1420070400,
    }),
  },
  google: {
    nome: "Google",
    autorizar: "https://accounts.google.com/o/oauth2/v2/auth",
    trocar: "https://oauth2.googleapis.com/token",
    perfil: "https://openidconnect.googleapis.com/v1/userinfo",
    // O Google só entrega a foto junto com o nome. Ele costuma ser o nome real, então é descartado aqui.
    escopo: "openid profile",
    ler: (p) => ({ externo: p.sub, apelido: "", foto: p.picture?.replace(/=s\d+-c$/, "=s128-c") }),
  },
  steam: { nome: "Steam" },
  github: {
    nome: "GitHub",
    autorizar: "https://github.com/login/oauth/authorize",
    trocar: "https://github.com/login/oauth/access_token",
    perfil: "https://api.github.com/user",
    escopo: "",
    ler: (p) => ({
      externo: String(p.id),
      apelido: p.login,
      foto: `https://avatars.githubusercontent.com/u/${p.id}?s=128`,
      nascida: Date.parse(p.created_at) / 1000,
    }),
  },
};

/** Um motivo que a pessoa vê na página de entrada. */
class Falha extends Error {}

const agora = () => Math.floor(Date.now() / 1000);
const hexadecimal = (bytes) => [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
const sortear = (n = 32) => hexadecimal(crypto.getRandomValues(new Uint8Array(n)));
const json = (dados, status = 200) => Response.json(dados, { status, headers: { "cache-control": "no-store" } });
/** `motivo` é um código fixo, que o app traduz. */
const erro = (status, motivo, texto) => json({ erro: texto, motivo }, status);
const semRota = () => erro(404, "rota", "Esse endereço não existe.");
const limparCurto = (c) => (c ?? "").replace(/[^a-z0-9]/gi, "").toUpperCase().slice(0, 8);
const mostrar = (c) => `${c.slice(0, 4)}-${c.slice(4)}`;
const chaves = (env, s) => [env[`${s.toUpperCase()}_ID`], env[`${s.toUpperCase()}_SEGREDO`]];
/** A Steam não usa chave. Os outros só aparecem depois de configurados. */
const ligados = (env) => Object.keys(SERVICOS).filter((s) => s === "steam" || chaves(env, s).every(Boolean));

/** Um ajuste numérico, com valor padrão. */
function ajuste(env, nome, padrao) {
  const v = Number(env[nome] ?? padrao);
  if (!Number.isInteger(v) || v < 0) throw new Error(`Ajuste inválido: ${nome}`);
  return v;
}

function curto() {
  let c = "";
  while (c.length < 8) {
    const [b] = crypto.getRandomValues(new Uint8Array(1));
    // Descarta o fim da faixa, para todas as letras terem a mesma chance.
    if (b < 248) c += LETRAS[b % LETRAS.length];
  }
  return c;
}

/* ---------- Páginas ---------- */

class Html {
  constructor(texto) {
    this.texto = texto;
  }
}

const escapar = (t) => String(t).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const pintar = (v) => (v instanceof Html ? v.texto : Array.isArray(v) ? v.map(pintar).join("") : v === false || v == null ? "" : escapar(v));
/** Monta HTML escapando tudo o que entra, menos o que já foi montado aqui. */
const html = (partes, ...valores) => new Html(partes.reduce((s, p, i) => s + pintar(valores[i - 1]) + p));

/** Os textos na língua da pessoa. Os valores entram escapados, como em `html`. */
function falar(pedido, url) {
  const lingua = escolherLingua(url.searchParams.get("lingua"), lerCookie(pedido, "lingua"), pedido.headers.get("accept-language"));
  const t = (chave, valores = {}) =>
    new Html(LINGUAS[lingua][chave].split(/\{(\w+)\}/).map((parte, i) => (i % 2 ? pintar(valores[parte]) : escapar(parte))).join(""));
  return { lingua, t };
}

// Os botões dos serviços usam as cores do tema escuro do botão do Google.
// Ficam todos iguais, porque nenhum pode aparecer mais que ele.
const ESTILO = `:root{color-scheme:dark}*{box-sizing:border-box;margin:0}
body{min-height:100dvh;display:grid;place-content:center;justify-items:center;gap:28px;padding:24px 16px;background:#0a0a0a;color:#f5f5f5;font:16px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,Roboto,sans-serif}
main{width:min(400px,calc(100vw - 32px));padding:28px;border-radius:28px;background:#141414;border:1px solid #ffffff14;display:grid;gap:16px}
h1{font-size:26px;line-height:1.2;letter-spacing:-.02em}h2{font-size:15px;margin-top:8px}p{color:#a3a3a3;overflow-wrap:anywhere}b{color:#f5f5f5}
form{display:grid;gap:10px}label{display:grid;gap:6px;color:#a3a3a3;font-size:14px}
button,input{font:inherit;width:100%;min-height:50px;border-radius:99px;border:0;padding:0 20px;color:inherit;background:#ffffff14}
button{font-weight:600;cursor:pointer;transition:background .2s}button:hover{background:#ffffff24}
button.principal{background:#f5f5f5;color:#0a0a0a}button.principal:hover{background:#fff}
svg{width:20px;height:20px;flex:none}
.marca{position:relative;height:39px;display:grid;place-items:center}.marca svg{width:102px;height:auto}.marca canvas{position:absolute;inset:0;margin:auto;width:117px;height:22.5px}.anda svg{visibility:hidden}
button.servico{display:flex;align-items:center;gap:10px;min-height:48px;padding:0 14px 0 13px;background:#131314;border:1px solid #8e918f;color:#e3e3e3}button.servico span{flex:1}button.servico:hover{background:#242426}
ul{list-style:none;padding:0;display:grid;gap:10px;color:#a3a3a3}li{display:flex;align-items:center;gap:10px}li span{min-width:0;overflow-wrap:anywhere}ul.lista{list-style:disc;padding-left:20px}.lista li{display:list-item}
input{border-radius:16px;font-size:20px;letter-spacing:.08em;text-transform:uppercase}
button.leve{background:none;color:#a3a3a3;min-height:40px}button.perigo,.erro{color:#ff7a6e}
:focus-visible{outline:2px solid #f5f5f5;outline-offset:3px}
.codigo{font-size:32px;font-weight:700;letter-spacing:.08em;text-align:center;color:#f5f5f5}
a{color:#f5f5f5}small{color:#a3a3a3;text-align:center}
@media(prefers-reduced-motion:no-preference){main{animation:sobe .5s cubic-bezier(.22,1,.36,1)}@keyframes sobe{from{opacity:0;transform:translateY(12px)}}}`;

function pagina({ lingua }, titulo, corpo, { status = 200, cookies = [], cabeca } = {}) {
  const nonce = sortear(16);
  const tudo = html`<!DOCTYPE html><html lang="${lingua === "pt" ? "pt-BR" : lingua}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${titulo} · SavePlus</title><link rel="icon" href="/favicon.ico" sizes="32x32"><link rel="icon" href="/favicon.svg" type="image/svg+xml"><link rel="apple-touch-icon" href="/apple-touch-icon.png">${cabeca}<style nonce="${nonce}">${new Html(ESTILO)}</style></head><body><div class="marca">${new Html(NOME_DESENHADO)}</div><script nonce="${nonce}" src="/logo.js"></script><main><h1>${titulo}</h1>${corpo}</main></body></html>`;
  const r = new Response(tudo.texto, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8",
      "content-security-policy": `default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'`,
      "x-content-type-options": "nosniff",
      "x-frame-options": "DENY",
      "referrer-policy": "same-origin",
      "strict-transport-security": "max-age=31536000",
      "cache-control": "no-store",
    },
  });
  for (const c of cookies) r.headers.append("set-cookie", c);
  return r;
}

function arquivo([tipo, conteudo]) {
  return new Response(conteudo, {
    headers: { "content-type": tipo, "x-content-type-options": "nosniff", "cache-control": "public, max-age=86400" },
  });
}

function ir(para, cookies = []) {
  const r = new Response(null, { status: 303, headers: { location: para, "cache-control": "no-store" } });
  for (const c of cookies) r.headers.append("set-cookie", c);
  return r;
}

/* ---------- Cookies e sessão ---------- */

// Com "__Host-", o navegador só aceita por HTTPS e nunca de outro endereço.
const cookie = (nome, valor, dura) => `__Host-${nome}=${valor}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=${dura}`;

function lerCookie(pedido, nome) {
  const achado = (pedido.headers.get("cookie") ?? "").split("; ").find((c) => c.startsWith(`__Host-${nome}=`));
  return achado?.slice(achado.indexOf("=") + 1) ?? null;
}

async function quemE(pedido, env) {
  const codigo = lerCookie(pedido, "sessao");
  if (!HEX64.test(codigo ?? "")) return null;
  return env.NUVEM_DB.prepare(
    `SELECT c.id, ${NOME} AS nome FROM sessoes s JOIN contas c ON c.id = s.conta
     WHERE s.resumo = ? AND s.expira > ? AND c.bloqueada = 0`,
  )
    .bind(await resumo(codigo), agora())
    .first();
}

/* ---------- Conversa com os serviços ---------- */

const enderecoDaVolta = (url, servico) => `${url.origin}/v1/login/${servico}/volta`;

async function enderecoDoServico(env, url, servico, estado, verificador) {
  const volta = enderecoDaVolta(url, servico);
  if (servico === "steam") {
    const escolher = `${OPENID}/identifier_select`;
    return `${STEAM}?${new URLSearchParams({
      "openid.ns": OPENID,
      "openid.mode": "checkid_setup",
      "openid.return_to": `${volta}?state=${estado}`,
      "openid.realm": url.origin,
      "openid.identity": escolher,
      "openid.claimed_id": escolher,
    })}`;
  }
  const { autorizar, escopo } = SERVICOS[servico];
  const soma = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verificador)));
  const desafio = btoa(String.fromCharCode(...soma)).replaceAll("+", "-").replaceAll("/", "_").replace("=", "");
  return `${autorizar}?${new URLSearchParams({
    response_type: "code",
    client_id: chaves(env, servico)[0],
    redirect_uri: volta,
    scope: escopo,
    state: estado,
    code_challenge: desafio,
    code_challenge_method: "S256",
  })}`;
}

/** O valor de um campo que veio uma vez só. Repetido, é tratado como ausente. */
function campo(busca, nome) {
  const v = busca.getAll(nome);
  return v.length === 1 ? v[0] : "";
}

const chamar = (endereco, opcoes = {}) =>
  fetch(endereco, {
    redirect: "manual",
    signal: AbortSignal.timeout(10_000),
    ...opcoes,
    headers: { accept: "application/json", "user-agent": "SavePlus", ...opcoes.headers },
  });

const limparNome = (n) => String(n ?? "").replace(/\p{C}/gu, "").trim().slice(0, 60);

/** Só fotos guardadas pelos próprios serviços, para o app nunca buscar uma imagem em outro lugar. */
const fotoOficial = (f) =>
  /^https:\/\/(cdn\.discordapp\.com|avatars\.githubusercontent\.com|avatars(\.[a-z]+)?\.steamstatic\.com|lh3\.googleusercontent\.com)\/[\w./=-]+(\?[\w=&]+)?$/.test(f ?? "") ? f : "";

async function perguntarOAuth(env, url, servico, verificador) {
  const s = SERVICOS[servico];
  const [id, segredo] = chaves(env, servico);
  const troca = await chamar(s.trocar, {
    method: "POST",
    body: new URLSearchParams({
      grant_type: "authorization_code",
      code: campo(url.searchParams, "code"),
      redirect_uri: enderecoDaVolta(url, servico),
      client_id: id,
      client_secret: segredo,
      code_verifier: verificador,
    }),
  });
  const { access_token: acesso } = await troca.json();
  if (!troca.ok || typeof acesso !== "string") throw new Error(`troca recusada, ${troca.status}`);
  const r = await chamar(s.perfil, { headers: { authorization: `Bearer ${acesso}` } });
  if (!r.ok) throw new Error(`perfil recusado, ${r.status}`);
  const p = s.ler(await r.json());
  if (!/^\w{1,64}$/.test(p.externo ?? "") || p.externo === "undefined") throw new Error("perfil sem código");
  return { ...p, apelido: limparNome(p.apelido), foto: fotoOficial(p.foto) };
}

async function perguntarSteam(url) {
  const ler = (n) => campo(url.searchParams, n);
  const assinados = ler("openid.signed").split(",");
  const externo = /^https:\/\/steamcommunity\.com\/openid\/id\/(\d{17})$/.exec(ler("openid.claimed_id"))?.[1];
  const certo =
    externo &&
    ler("openid.ns") === OPENID &&
    ler("openid.mode") === "id_res" &&
    ler("openid.op_endpoint") === STEAM &&
    ler("openid.identity") === ler("openid.claimed_id") &&
    ler("openid.return_to") === `${enderecoDaVolta(url, "steam")}?state=${ler("state")}` &&
    ["op_endpoint", "claimed_id", "identity", "return_to", "response_nonce"].every((c) => assinados.includes(c));
  if (!certo) throw new Error("resposta da Steam fora do esperado");
  // Só a própria Steam sabe conferir a assinatura.
  const corpo = new URLSearchParams([...url.searchParams].filter(([n]) => n.startsWith("openid.")));
  corpo.set("openid.mode", "check_authentication");
  const r = await chamar(STEAM, { method: "POST", body: corpo });
  if (!r.ok || !(await r.text()).split("\n").includes("is_valid:true")) throw new Error("assinatura não confirmada");
  return { externo, ...(await perfilDaSteam(externo)) };
}

/** O nome e a foto públicos da Steam, sem precisar de chave. Se ela não responder, a entrada segue sem eles. */
async function perfilDaSteam(externo) {
  try {
    const r = await chamar(`https://steamcommunity.com/profiles/${externo}?xml=1`, { signal: AbortSignal.timeout(4000) });
    if (!r.ok) throw new Error(`perfil recusado, ${r.status}`);
    const xml = await r.text();
    const ler = (n) => new RegExp(`<${n}><!\\[CDATA\\[(.*?)\\]\\]></${n}>`).exec(xml)?.[1];
    // Os outros servidores de fotos só redirecionam para este, e o app não segue desvios.
    const foto = ler("avatarFull")?.replace(/^https:\/\/avatars\.[a-z]+\.steamstatic\.com\//, "https://avatars.steamstatic.com/");
    return { apelido: limparNome(ler("steamID")), foto: fotoOficial(foto) || null };
  } catch (e) {
    console.error("perfil da Steam:", e.message);
    return { apelido: "", foto: null };
  }
}

/* ---------- Entrar ---------- */

/** Poucas entradas por minuto de cada endereço, para um robô não encher o banco. */
const podeTentar = async (pedido, env) =>
  !env.LOGIN_POR_IP || (await env.LOGIN_POR_IP.limit({ key: pedido.headers.get("cf-connecting-ip") ?? "" })).success;

async function comecar(env, url, servico, dados, quem, fala, cookies = []) {
  if (!ligados(env).includes(servico)) return erro(404, "servico_desligado", "Essa forma de entrar não está ligada.");
  const [estado, verificador] = [sortear(), sortear()];
  const banco = env.NUVEM_DB;
  await banco.batch([
    banco.prepare("DELETE FROM idas WHERE expira < ?").bind(agora()),
    banco.prepare("DELETE FROM sessoes WHERE expira < ?").bind(agora()),
    banco
      .prepare("INSERT INTO idas (resumo, servico, verificador, codigo, conta, expira) VALUES (?, ?, ?, ?, ?, ?)")
      .bind(await resumo(estado), servico, verificador, limparCurto(dados.get("codigo")), dados.get("ligar") && quem ? quem.id : null, agora() + IDA),
  ]);
  const para = await enderecoDoServico(env, url, servico, estado, verificador);
  // Um redirecionamento direto do formulário seria barrado pela regra form-action da própria página.
  const { t } = fala;
  const link = html`<a href="${para}">${t("continuar")}</a>`;
  return pagina(fala, t("abrindo", { servico: SERVICOS[servico].nome }), html`<p>${t("abrindo_nota", { link })}</p>`, {
    cabeca: html`<meta http-equiv="refresh" content="0;url=${para}">`,
    cookies: [cookie("login", estado, IDA), ...cookies],
  });
}

const enderecoDeLigar = (codigo, motivo) => {
  const b = new URLSearchParams();
  if (codigo) b.set("codigo", mostrar(codigo));
  if (motivo) b.set("erro", motivo);
  return `/ligar${b.size ? `?${b}` : ""}`;
};

async function voltar(pedido, env, url, servico) {
  const sem = cookie("login", "", 0);
  const estado = campo(url.searchParams, "state");
  // O código da volta tem de ser o mesmo que este navegador recebeu ao começar.
  const certo = HEX64.test(estado) && lerCookie(pedido, "login") === estado;
  const ida =
    certo &&
    (await env.NUVEM_DB.prepare("DELETE FROM idas WHERE resumo = ? AND servico = ? AND expira > ? RETURNING verificador, codigo, conta")
      .bind(await resumo(estado), servico, agora())
      .first());
  if (!ida) return ir(enderecoDeLigar("", "expirou"), [sem]);
  try {
    if (url.searchParams.has("error") || campo(url.searchParams, "openid.mode") === "cancel") throw new Falha("cancelou");
    const p = await (servico === "steam" ? perguntarSteam(url) : perguntarOAuth(env, url, servico, ida.verificador)).catch((e) => {
      console.error(`entrada por ${servico}:`, e.message);
      throw new Falha("servico");
    });
    if (ida.conta) {
      await somarServico(pedido, env, servico, p, ida.conta);
      return ir(enderecoDeLigar(ida.codigo), [sem]);
    }
    const conta = await acharOuCriar(env, servico, p);
    const sessao = sortear();
    await env.NUVEM_DB.prepare("INSERT INTO sessoes (resumo, conta, expira) VALUES (?, ?, ?)")
      .bind(await resumo(sessao), conta, agora() + SESSAO)
      .run();
    return ir(enderecoDeLigar(ida.codigo), [cookie("sessao", sessao, SESSAO), sem]);
  } catch (e) {
    if (!(e instanceof Falha)) throw e;
    return ir(enderecoDeLigar(ida.codigo, e.message), [sem]);
  }
}

const donoDe = (env, servico, externo) =>
  env.NUVEM_DB.prepare(
    "SELECT c.id, c.bloqueada FROM entradas e JOIN contas c ON c.id = e.conta WHERE e.servico = ? AND e.externo = ?",
  )
    .bind(servico, externo)
    .first();

/** O nome e a foto podem ter mudado no serviço. O que não veio desta vez fica como estava. */
const atualizar = (env, servico, { externo, apelido, foto }, usada = null) =>
  env.NUVEM_DB.prepare(
    `UPDATE entradas SET apelido = COALESCE(NULLIF(?1, ''), apelido), foto = COALESCE(?2, foto), usada = COALESCE(?3, usada)
     WHERE servico = ?4 AND externo = ?5`,
  )
    .bind(apelido, foto, usada, servico, externo)
    .run();

/** Busca o perfil público da Steam de quem a ligou antes de a nuvem mostrar fotos. */
export async function completarSteam(env, conta) {
  const externo = await env.NUVEM_DB.prepare("SELECT externo FROM entradas WHERE conta = ? AND servico = 'steam'").bind(conta).first("externo");
  if (externo) await atualizar(env, "steam", { externo, ...(await perfilDaSteam(externo)) });
}

async function acharOuCriar(env, servico, p) {
  const { externo, apelido, foto, nascida } = p;
  const dono = await donoDe(env, servico, externo);
  if (dono?.bloqueada) throw new Falha("bloqueada");
  if (dono) {
    await atualizar(env, servico, p, agora());
    return dono.id;
  }
  if (nascida !== undefined && !(nascida <= agora() - ajuste(env, "IDADE_MINIMA_DIAS", 30) * DIA)) throw new Falha("nova");
  const id = sortear(16);
  const banco = env.NUVEM_DB;
  const hoje = Math.floor(agora() / DIA) * DIA;
  const [criada, entrada] = await banco.batch([
    banco
      .prepare("INSERT INTO contas (id, nome, criado) SELECT ?1, ?2, ?3 WHERE (SELECT COUNT(*) FROM contas WHERE criado >= ?4) < ?5")
      .bind(id, apelido, agora(), hoje, ajuste(env, "CONTAS_POR_DIA", 200)),
    banco
      .prepare("INSERT OR IGNORE INTO entradas (servico, externo, conta, apelido, foto, usada, ligada) SELECT ?1, ?2, id, ?3, ?4, ?5, ?5 FROM contas WHERE id = ?6")
      .bind(servico, externo, apelido, foto ?? "", agora(), id),
    // Duas janelas entrando juntas: a segunda não deixa uma conta vazia para trás.
    banco.prepare("DELETE FROM contas WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM entradas WHERE conta = ?1)").bind(id),
  ]);
  if (!criada.meta.changes) throw new Falha("cheio");
  if (!entrada.meta.changes) throw new Falha("expirou");
  return id;
}

async function somarServico(pedido, env, servico, p, conta) {
  const { externo, apelido, foto } = p;
  if ((await quemE(pedido, env))?.id !== conta) throw new Falha("expirou");
  const dono = await donoDe(env, servico, externo);
  if (dono && dono.id !== conta) throw new Falha("outra");
  if (dono) return void (await atualizar(env, servico, p));
  const { meta } = await env.NUVEM_DB.prepare("INSERT OR IGNORE INTO entradas (servico, externo, conta, apelido, foto, ligada) VALUES (?, ?, ?, ?, ?, ?)")
    .bind(servico, externo, conta, apelido, foto ?? "", agora())
    .run();
  if (!meta.changes) throw new Falha("repetido");
}

/* ---------- Página /ligar ---------- */

const escondido = (nome, valor) => html`<input type="hidden" name="${nome}" value="${valor}">`;

/** O app que espera a confirmação deste código curto. */
const aparelhoDe = (env, codigo) =>
  env.NUVEM_DB.prepare("SELECT aparelho FROM pedidos WHERE curto = ? AND conta IS NULL AND expira > ?").bind(codigo, agora()).first();

const faltaFoto = (env, conta, servico) =>
  env.NUVEM_DB.prepare("SELECT 1 FROM entradas WHERE conta = ? AND servico = ? AND foto = ''").bind(conta, servico).first();

async function paginaDeLigar(pedido, env, url, fala) {
  const { t, lingua } = fala;
  // A língua que o app pediu vale também para as próximas páginas.
  const cookies = url.searchParams.has("lingua") ? [cookie("lingua", lingua, 365 * DIA)] : [];
  const codigo = limparCurto(url.searchParams.get("codigo"));
  const motivo = url.searchParams.get("erro");
  const falha = motivo && html`<p class="erro" role="alert">${t(Object.hasOwn(LINGUAS.pt, `falha_${motivo}`) ? `falha_${motivo}` : "falha")}</p>`;
  const quem = await quemE(pedido, env);
  // O botão "Entrar com Discord" do app já escolheu o serviço. Depois de um erro, a pessoa escolhe de novo aqui.
  // Com a conta já aberta, só passa pelo serviço para buscar uma foto que falta.
  const servico = url.searchParams.get("servico");
  if (
    codigo && !motivo && ligados(env).includes(servico) &&
    (!quem || (await faltaFoto(env, quem.id, servico))) &&
    (await aparelhoDe(env, codigo)) && (await podeTentar(pedido, env))
  ) {
    return comecar(env, url, servico, new URLSearchParams(quem ? { codigo, ligar: "1" } : { codigo }), quem, fala, cookies);
  }
  if (!quem) {
    const botoes = ligados(env).map(
      (s) => html`<form method="post" action="/v1/login/${s}">${escondido("codigo", codigo)}<button class="servico">${new Html(LOGOS[s])}<span>${t("entrar_com", { servico: SERVICOS[s].nome })}</span></button></form>`,
    );
    return pagina(fala, t("entrar"), html`<p>${t("entrar_nota")}</p>${falha}${botoes}<small>${t("privacidade")} <a href="/privacidade">${t("priv")}</a></small>`, { cookies });
  }
  const sair = html`<form method="post" action="/v1/login/sair">${escondido("codigo", codigo)}<button class="leve">${t("outra_conta")}</button></form>`;
  if (codigo) {
    const p = await aparelhoDe(env, codigo);
    if (!p) return pagina(fala, t("vencido"), html`${falha}<p>${t("vencido_nota")}</p><p><a href="/ligar">${t("ver_conta")}</a></p>`, { status: 404, cookies });
    const valores = { aparelho: p.aparelho, nome: html`<b>${quem.nome}</b>` };
    return pagina(
      fala,
      t("ligar"),
      html`${falha}<p>${t(quem.nome ? "ligar_conta" : "ligar_sem_nome", valores)}</p><p class="codigo">${mostrar(codigo)}</p><p>${t("ligar_aviso")}</p>
      <form method="post" action="/v1/login/confirmar">${escondido("codigo", codigo)}<button class="principal">${t("confirmar")}</button></form>${sair}`,
      { cookies },
    );
  }
  const { results } = await env.NUVEM_DB.prepare("SELECT servico, apelido, foto FROM entradas WHERE conta = ?").bind(quem.id).all();
  const faltam = ligados(env).filter((s) => !results.some((r) => r.servico === s));
  const semFoto = ligados(env).filter((s) => results.some((r) => r.servico === s && !r.foto));
  const botao = (s, texto) =>
    html`<form method="post" action="/v1/login/${s}">${escondido("ligar", "1")}<button class="servico">${new Html(LOGOS[s])}<span>${t(texto, { servico: SERVICOS[s].nome })}</span></button></form>`;
  return pagina(
    fala,
    t("conta"),
    html`${falha}
    <form method="get" action="/ligar"><label>${t("campo_codigo")}<input name="codigo" maxlength="9" required autocomplete="off" spellcheck="false"></label><button class="principal">${t("ligar_botao")}</button></form>
    <h2>${t("formas")}</h2><ul>${results.map((r) => html`<li>${new Html(LOGOS[r.servico])}<span>${SERVICOS[r.servico].nome}${r.apelido && ` (${r.apelido})`}</span></li>`)}</ul>
    ${semFoto.map((s) => botao(s, "buscar_foto"))}${faltam.map((s) => botao(s, "ligar_servico"))}
    ${sair}
    <form method="get" action="/v1/login/apagar"><button class="leve perigo">${t("apagar")}</button></form>`,
    { cookies },
  );
}

async function confirmar(env, dados, quem, fala) {
  const { t } = fala;
  const { meta } = await env.NUVEM_DB.prepare("UPDATE pedidos SET conta = ? WHERE curto = ? AND conta IS NULL AND expira > ?")
    .bind(quem.id, limparCurto(dados.get("codigo")), agora())
    .run();
  return meta.changes
    ? pagina(fala, t("pronto"), html`<p>${t("pronto_nota")}</p>`)
    : pagina(fala, t("vencido"), html`<p>${t("vencido_nota")}</p>`, { status: 404 });
}

/* ---------- App ---------- */

async function lerJson(pedido) {
  if (!/^application\/json\b/.test(pedido.headers.get("content-type") ?? "")) return {};
  const v = await pedido.json().catch(() => null);
  return v && typeof v === "object" ? v : {};
}

async function pedir(pedido, env, url) {
  const { nome } = await lerJson(pedido);
  const limpo = typeof nome === "string" ? nome.replace(/\p{C}/gu, "").trim().slice(0, 40) : "";
  const [codigo, c] = [sortear(), curto()];
  const banco = env.NUVEM_DB;
  await banco.batch([
    banco.prepare("DELETE FROM pedidos WHERE expira < ?").bind(agora()),
    banco.prepare("INSERT INTO pedidos (resumo, curto, aparelho, expira) VALUES (?, ?, ?, ?)").bind(await resumo(codigo), c, limpo || "Computador", agora() + PEDIDO),
  ]);
  return json({ codigo, mostrar: mostrar(c), endereco: `${url.origin}/ligar?codigo=${mostrar(c)}`, expira_em: PEDIDO, intervalo: 3 });
}

async function entregarChave(pedido, env) {
  const { codigo } = await lerJson(pedido);
  const sumiu = () => erro(404, "vencido", "Esse pedido venceu. Peça para entrar de novo.");
  if (typeof codigo !== "string" || !HEX64.test(codigo)) return sumiu();
  const banco = env.NUVEM_DB;
  const r = await resumo(codigo);
  const p = await banco.prepare("SELECT conta FROM pedidos WHERE resumo = ? AND expira > ?").bind(r, agora()).first();
  if (!p) return sumiu();
  if (!p.conta) return json({ esperando: true }, 202);
  // Apagar primeiro garante que o mesmo pedido nunca rende duas chaves.
  const conta = await banco.prepare("DELETE FROM pedidos WHERE resumo = ? RETURNING conta").bind(r).first("conta");
  const dona = conta && (await banco.prepare(`SELECT ${NOME} AS nome FROM contas c WHERE c.id = ? AND c.bloqueada = 0`).bind(conta).first());
  if (!dona) return sumiu();
  const chave = sortear();
  await ligarChave(env, chave, conta);
  return json({ chave, nome: dona.nome });
}

/* ---------- Rotas ---------- */

/** Atende /ligar e /v1/login/. Devolve null se o endereço não for daqui. */
/** O Google pede este endereço para abrir a entrada a qualquer pessoa. */
function privacidade(fala) {
  const { t } = fala;
  return pagina(
    fala,
    t("priv"),
    html`<p>${t("priv_intro")}</p>
    <ul class="lista"><li>${t("priv_conta")}</li><li>${t("priv_saves")}</li><li>${t("priv_computador")}</li></ul>
    <p>${t("priv_uso")}</p><p>${t("priv_onde")}</p><p>${t("priv_cookies")}</p>
    <p>${t("priv_apagar", { link: html`<a href="/ligar">SavePlus</a>` })}</p>`,
  );
}

export async function login(pedido, env, url) {
  const partes = url.pathname.slice(1).split("/");
  const metodo = pedido.method;
  if (metodo === "GET" && Object.hasOwn(ARQUIVOS, url.pathname)) return arquivo(ARQUIVOS[url.pathname]);
  if (url.pathname === "/ligar") return metodo === "GET" ? paginaDeLigar(pedido, env, url, falar(pedido, url)) : semRota();
  if (url.pathname === "/privacidade") return metodo === "GET" ? privacidade(falar(pedido, url)) : semRota();
  if (partes[0] !== "v1" || partes[1] !== "login") return null;
  const fala = falar(pedido, url);
  const { t } = fala;
  const [acao, fim, ...resto] = partes.slice(2);
  if (metodo === "GET" && fim === "volta" && !resto.length && Object.hasOwn(SERVICOS, acao)) return voltar(pedido, env, url, acao);
  if (fim !== undefined) return semRota();
  if (metodo === "GET" && acao === "servicos") return json({ servicos: ligados(env) });
  if (metodo === "GET" && acao === "apagar") {
    return (await quemE(pedido, env))
      ? pagina(fala, t("apagar_titulo"), html`<p>${t("apagar_nota")}</p><form method="post" action="/v1/login/apagar"><button class="perigo">${t("apagar_botao")}</button></form><p><a href="/ligar">${t("voltar")}</a></p>`)
      : ir("/ligar");
  }
  if (metodo !== "POST") return semRota();
  // Todos os envios daqui são pequenos.
  const tamanho = pedido.headers.get("content-length");
  if (tamanho === null || Number(tamanho) > 2048) return erro(413, "grande", "Pedido grande demais.");
  const gasta = acao === "pedir" || Object.hasOwn(SERVICOS, acao);
  if (gasta && !(await podeTentar(pedido, env))) {
    return acao === "pedir"
      ? erro(429, "muitos_pedidos", "Muitas tentativas seguidas. Espere um minuto e tente de novo.")
      : pagina(fala, t("muitos"), html`<p>${t("muitos_nota")}</p><p><a href="/ligar">${t("voltar")}</a></p>`, { status: 429 });
  }
  if (acao === "pedir") return pedir(pedido, env, url);
  if (acao === "chave") return entregarChave(pedido, env);

  // Daqui em diante são formulários das nossas páginas. Um envio vindo de outro site é barrado.
  if (pedido.headers.get("origin") !== url.origin) return erro(403, "origem", "Esse envio não veio do SavePlus.");
  const dados = new URLSearchParams(await pedido.text());
  const quem = await quemE(pedido, env);
  if (Object.hasOwn(SERVICOS, acao)) return comecar(env, url, acao, dados, quem, fala);
  if (acao === "sair") {
    const codigo = lerCookie(pedido, "sessao");
    if (codigo) await env.NUVEM_DB.prepare("DELETE FROM sessoes WHERE resumo = ?").bind(await resumo(codigo)).run();
    return ir(enderecoDeLigar(limparCurto(dados.get("codigo"))), [cookie("sessao", "", 0)]);
  }
  if (acao === "confirmar") return quem ? confirmar(env, dados, quem, fala) : ir(enderecoDeLigar(limparCurto(dados.get("codigo"))));
  if (acao === "apagar") {
    if (!quem) return ir("/ligar");
    // Sai do login primeiro, para nenhum app novo ligar enquanto os arquivos são apagados.
    await env.NUVEM_DB.prepare("DELETE FROM pedidos WHERE conta = ?").bind(quem.id).run();
    await apagarConta(env, quem.id);
    await env.NUVEM_DB.prepare("DELETE FROM contas WHERE id = ?").bind(quem.id).run();
    return pagina(fala, t("apagada"), html`<p>${t("apagada_nota")}</p>`, { cookies: [cookie("sessao", "", 0)] });
  }
  return semRota();
}
