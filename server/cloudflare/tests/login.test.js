// Roda o login no motor da própria Cloudflare, com serviços de mentira no lugar dos reais.
// Use: node --test tests/login.test.js
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { after, before, beforeEach, test } from "node:test";
import { LINGUAS, escolherLingua } from "../src/languages.js";
import { Miniflare, Response, convertV4MiniflareOptions } from "miniflare";

const SITE = "https://nuvem.exemplo";
const STEAM = "https://steamcommunity.com/openid/login";
const ler = (a) => readFileSync(new URL(`../${a}`, import.meta.url), "utf8");
const somar = (t, forma = "hex") => createHash("sha256").update(t).digest(forma);
const antigo = "80351110224678912";
const novo = String(BigInt(Date.now() - 1420070400000) << 22n);

/** O código que o serviço de mentira recebe é "pessoa.desafio". */
async function servicos(pedido) {
  const { host, pathname } = new URL(pedido.url);
  if (host === "steamcommunity.com") {
    const c = new URLSearchParams(await pedido.text());
    return new Response(`ns:http://specs.openid.net/auth/2.0\nis_valid:${c.get("openid.mode") === "check_authentication" && c.get("openid.sig") === "boa"}\n`);
  }
  if (pedido.method === "POST") {
    const c = new URLSearchParams(await pedido.text());
    const [quem, desafio] = c.get("code").split(".");
    const certo = c.get("client_secret") === "segredo" && somar(c.get("code_verifier"), "base64url") === desafio;
    return certo ? Response.json({ access_token: quem }) : Response.json({ error: "invalid_grant" }, { status: 400 });
  }
  const quem = pedido.headers.get("authorization").slice(7);
  if (host === "discord.com" && pathname === "/api/users/@me") return Response.json({ id: quem, username: "<b>ana</b>" });
  if (host === "api.github.com") return Response.json({ id: Number(quem), login: "gato", created_at: "2015-01-01T00:00:00Z" });
  return Response.json({ sub: quem });
}

let mf, banco;
before(async () => {
  mf = new Miniflare(convertV4MiniflareOptions({
    modules: ["index", "login", "languages", "logos", "keys", "backups", "logo"].map((n) => ({ type: "ESModule", path: `${n}.js`, contents: ler(`src/${n}.js`) })),
    compatibilityDate: "2026-12-01",
    d1Databases: ["NUVEM_DB"],
    r2Buckets: ["ARQUIVOS"],
    ratelimits: { POR_IP: { namespace_id: "1", simple: { limit: 1000, period: 60 } }, LOGIN_POR_IP: { namespace_id: "2", simple: { limit: 1000, period: 60 } } },
    bindings: { DISCORD_ID: "id", DISCORD_SEGREDO: "segredo", GITHUB_ID: "id", GITHUB_SEGREDO: "segredo", CONTAS_POR_DIA: "3", TOTAL_MB: "10", CONTA_MB: "5", ARQUIVO_MB: "1", COPIAS_POR_JOGO: "2", ENVIOS_POR_DIA: "9", ENVIOS_POR_CONTA: "9" },
    outboundService: servicos,
  }));
  banco = await mf.getD1Database("NUVEM_DB");
  for (const a of ["0001_inicio", "0002_login", "0003_foto", "0004_escolha_e_limite", "0005_foto_da_steam", "0006_nick"]) {
    // Um comando por vez, sem quebrar os gatilhos ao meio.
    const sql = ler(`migrations/${a}.sql`).replace(/--.*$/gm, "");
    for (const c of sql.match(/\s*CREATE TRIGGER[\s\S]*?END;|[^;]+;/g)) await banco.prepare(c).run();
  }
});
beforeEach(() => banco.batch(["contas", "chaves", "pedidos", "idas"].map((t) => banco.prepare(`DELETE FROM ${t}`))));
after(() => mf.dispose());

class Navegador {
  cookies = new Map();
  async ir(caminho, opcoes = {}) {
    const r = await mf.dispatchFetch(SITE + caminho, {
      redirect: "manual",
      ...opcoes,
      headers: { "accept-language": "pt-BR,pt;q=0.9", cookie: [...this.cookies].map((c) => c.join("=")).join("; "), ...opcoes.headers },
    });
    for (const c of r.headers.getSetCookie()) {
      assert.match(c, /^__Host-.*Secure; HttpOnly; SameSite=Lax/);
      const [n, v] = c.split(";")[0].split("=");
      if (v) this.cookies.set(n, v);
      else this.cookies.delete(n);
    }
    return r;
  }
  form(caminho, campos = {}, origin = SITE) {
    return this.ir(caminho, { method: "POST", headers: { origin }, body: new URLSearchParams(campos) });
  }
  async comecar(servico, campos) {
    const r = await this.form(`/v1/login/${servico}`, campos);
    const texto = await r.text();
    assert.equal(r.status, 200, texto);
    return new URL(/href="(https:[^"]+)"/.exec(texto)[1].replaceAll("&#38;", "&")).searchParams;
  }
  async voltar(servico, campos) {
    const r = await this.ir(`/v1/login/${servico}/volta?${new URLSearchParams(campos)}`);
    assert.equal(r.status, 303);
    return r.headers.get("location");
  }
  async entrar(servico, quem, campos) {
    const c = await this.comecar(servico, campos);
    assert.equal(c.get("redirect_uri"), `${SITE}/v1/login/${servico}/volta`);
    return this.voltar(servico, { code: `${quem}.${c.get("code_challenge")}`, state: c.get("state") });
  }
}

const app = async (rota, corpo) => {
  const r = await mf.dispatchFetch(`${SITE}/v1/login/${rota}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(corpo) });
  return [r.status, await r.json()];
};
const contar = (t) => banco.prepare(`SELECT COUNT(*) AS n FROM ${t}`).first("n");

test("o app entra na conta com o código confirmado", async () => {
  assert.equal((await mf.dispatchFetch(`${SITE}/v1/saude`)).status, 200);
  const [, p] = await app("pedir", { nome: "<i>Mac</i>" });
  assert.equal(p.endereco, `${SITE}/ligar?codigo=${p.mostrar}`);
  const n = new Navegador();
  const inicio = await (await n.ir(`/ligar?codigo=${p.mostrar}`)).text();
  assert.match(inicio, /Entrar com Discord/);
  assert.doesNotMatch(inicio, /Google/);
  assert.equal(await n.entrar("discord", antigo, { codigo: p.mostrar }), `/ligar?codigo=${p.mostrar}`);
  const r = await n.ir(`/ligar?codigo=${p.mostrar}`);
  assert.match(r.headers.get("content-security-policy"), /default-src 'none'/);
  const tela = await r.text();
  assert.ok(tela.includes(p.mostrar) && !tela.includes("<i>") && !tela.includes("<b>ana"));
  assert.equal((await app("chave", { codigo: p.codigo }))[0], 202);
  assert.equal((await n.form("/v1/login/confirmar", { codigo: p.mostrar })).status, 200);
  assert.equal((await app("chave", { codigo: p.mostrar }))[0], 404);
  const [s, { chave }] = await app("chave", { codigo: p.codigo });
  assert.equal(s, 200);
  const lista = await mf.dispatchFetch(`${SITE}/v1/copias`, { headers: { authorization: `Bearer ${chave}` } });
  assert.equal(lista.status, 200, "a chave vale na nuvem");
  assert.equal(await banco.prepare("SELECT resumo FROM chaves").first("resumo"), somar(chave));
  assert.equal((await app("chave", { codigo: p.codigo }))[0], 404);

  const conta = await banco.prepare("SELECT id FROM contas").first("id");
  await banco.prepare("UPDATE contas SET bloqueada = 1 WHERE id = ?").bind(conta).run();
  assert.equal(await contar("chaves"), 0);
  assert.equal(await contar("sessoes"), 0);
  assert.equal(await new Navegador().entrar("discord", antigo), "/ligar?erro=bloqueada");
});

test("envio de outro site, entrada roubada e código trocado não passam", async () => {
  const [, p] = await app("pedir", {});
  const n = new Navegador();
  await n.entrar("discord", antigo);
  for (const rota of ["confirmar", "sair", "apagar", "discord"]) {
    assert.equal((await n.form(`/v1/login/${rota}`, { codigo: p.mostrar }, "https://outro.com")).status, 403);
  }
  const a = new Navegador();
  const c = await a.comecar("discord");
  const volta = { code: `${antigo}.${c.get("code_challenge")}`, state: c.get("state") };
  assert.equal(await new Navegador().voltar("discord", volta), "/ligar?erro=expirou");
  assert.equal(await a.voltar("github", volta), "/ligar?erro=expirou");
  const b = new Navegador();
  const d = await b.comecar("discord");
  assert.equal(await b.voltar("discord", { code: `${antigo}.outro`, state: d.get("state") }), "/ligar?erro=servico");
  assert.equal(await b.voltar("discord", { code: `${antigo}.outro`, state: d.get("state") }), "/ligar?erro=expirou");
  const grande = await n.form("/v1/login/confirmar", { codigo: "x".repeat(3000) });
  assert.equal(grande.status, 413);
});

test("conta nova demais e teto por dia", async () => {
  assert.equal(await new Navegador().entrar("discord", novo), "/ligar?erro=nova");
  for (const id of ["1", "2", "3"]) assert.equal(await new Navegador().entrar("github", id), "/ligar");
  assert.equal(await new Navegador().entrar("github", "4"), "/ligar?erro=cheio");
  assert.equal(await new Navegador().entrar("github", "3"), "/ligar", "quem já tem conta continua entrando");
  assert.equal(await contar("contas"), 3);
});

test("mais de um serviço na mesma conta, e apagar", async () => {
  const n = new Navegador();
  await n.entrar("discord", antigo);
  assert.equal(await n.entrar("github", "7", { ligar: "1" }), "/ligar");
  assert.equal(await new Navegador().entrar("github", "7"), "/ligar");
  assert.equal(await contar("contas"), 1);
  assert.equal(await n.entrar("github", "8", { ligar: "1" }), "/ligar?erro=repetido");
  const m = new Navegador();
  await m.entrar("github", "9");
  assert.equal(await m.entrar("discord", antigo, { ligar: "1" }), "/ligar?erro=outra");
  assert.match(await (await n.ir("/ligar")).text(), /Discord.*GitHub/);
  assert.equal((await n.form("/v1/login/apagar")).status, 200);
  assert.equal(await contar("contas"), 1);
  assert.equal(await contar("entradas"), 1);
});

test("quem começou sem nome ganha o apelido do serviço ligado depois", async () => {
  const n = new Navegador();
  await n.entrar("discord", antigo);
  await banco.prepare("UPDATE contas SET nome = ''").run();
  await banco.prepare("UPDATE entradas SET servico = 'steam', apelido = ''").run();
  const ligar = async () => {
    const [, p] = await app("pedir", { nome: "Mac" });
    await n.form("/v1/login/confirmar", { codigo: p.mostrar });
    return (await app("chave", { codigo: p.codigo }))[1];
  };
  assert.equal((await ligar()).nome, "");
  await n.entrar("github", "7", { ligar: "1" });
  const { chave, nome } = await ligar();
  assert.equal(nome, "gato");
  const conta = await mf.dispatchFetch(`${SITE}/v1/conta`, { headers: { authorization: `Bearer ${chave}` } });
  const dados = await conta.json();
  assert.equal(dados.nome, "gato");
  assert.deepEqual(dados.entradas, ["steam", "github"], "a que a pessoa usou por último vem antes");
});

test("o botão do app vai direto ao serviço, e a confirmação continua", async () => {
  const servicos = await mf.dispatchFetch(`${SITE}/v1/login/servicos`);
  assert.deepEqual(await servicos.json(), { servicos: ["discord", "steam", "github"] });
  const [, p] = await app("pedir", { nome: "Mac" });
  const direto = `/ligar?codigo=${p.mostrar}&lingua=fr&servico=`;
  const n = new Navegador();
  const ida = await (await n.ir(`${direto}discord`)).text();
  const c = new URL(/href="(https:[^"]+)"/.exec(ida)[1].replaceAll("&#38;", "&"));
  assert.equal(c.host, "discord.com");
  assert.match(ida, /lang="fr"/);
  const volta = await n.voltar("discord", { code: `${antigo}.${c.searchParams.get("code_challenge")}`, state: c.searchParams.get("state") });
  assert.equal(volta, `/ligar?codigo=${p.mostrar}`);
  assert.equal((await app("chave", { codigo: p.codigo }))[0], 202, "ainda falta confirmar");
  assert.match(await (await n.ir(`${direto}discord`)).text(), /discord\.com/, "sem foto, passa pelo serviço para buscar");
  await banco.prepare("UPDATE entradas SET foto = 'https://cdn.discordapp.com/avatars/1/a.png'").run();
  assert.match(await (await n.ir(`${direto}discord`)).text(), /v1\/login\/confirmar/, "com a conta aberta e com foto, só confirma");

  const escolha = /v1\/login\/discord"/;
  const outro = new Navegador();
  for (const url of [`${direto}google`, `${direto}toString`, `${direto}discord&erro=cancelou`, "/ligar?codigo=AAAA-AAAA&servico=discord", "/ligar?servico=discord"]) {
    assert.match(await (await outro.ir(url)).text(), escolha, url);
  }
});

test("a Steam só vale com a resposta inteira e confirmada", async () => {
  const tentar = async (mudar = {}) => {
    const n = new Navegador();
    const c = await n.comecar("steam");
    assert.equal(c.get("openid.realm"), SITE);
    const volta = c.get("openid.return_to");
    const quem = "https://steamcommunity.com/openid/id/76561198000000001";
    return n.voltar("steam", {
      state: new URL(volta).searchParams.get("state"),
      "openid.ns": "http://specs.openid.net/auth/2.0",
      "openid.mode": "id_res",
      "openid.op_endpoint": STEAM,
      "openid.claimed_id": quem,
      "openid.identity": quem,
      "openid.return_to": volta,
      "openid.response_nonce": "2026-12-24T00:00:00Zabc",
      "openid.assoc_handle": "1",
      "openid.signed": "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle",
      "openid.sig": "boa",
      ...mudar,
    });
  };
  assert.equal(await tentar(), "/ligar");
  for (const m of [{ "openid.sig": "falsa" }, { "openid.op_endpoint": "https://outro.com" }, { "openid.return_to": "https://outro.com" }, { "openid.signed": "signed" }]) {
    assert.equal(await tentar(m), "/ligar?erro=servico", JSON.stringify(m));
  }
  assert.equal(await tentar({ "openid.mode": "cancel" }), "/ligar?erro=cancelou");
});

test("a página fala a língua da pessoa, e os erros trazem um código fixo", async () => {
  const [pt, ...outras] = Object.values(LINGUAS);
  const campos = (t) => [...t.matchAll(/\{\w+\}/g)].map(String).sort();
  for (const l of outras) {
    assert.deepEqual(Object.keys(l), Object.keys(pt));
    for (const [chave, texto] of Object.entries(l)) assert.deepEqual(campos(texto), campos(pt[chave]), chave);
  }
  assert.equal(escolherLingua(null, null, "ja,fr;q=0.5,de-CH;q=0.8"), "de");
  assert.equal(escolherLingua("xx", null, "ja"), "en");
  assert.equal(escolherLingua("constructor", null, null), "en");

  const n = new Navegador();
  for (const l of Object.keys(LINGUAS)) {
    const p = await mf.dispatchFetch(`${SITE}/privacidade?lingua=${l}`);
    const texto = await p.text();
    assert.equal(p.status, 200);
    assert.ok(texto.includes(LINGUAS[l].priv_intro.slice(0, 20)) && texto.includes(LINGUAS[l].apagar), l);
  }
  assert.match(await (await n.ir("/ligar?lingua=es")).text(), /lang="es"[\s\S]*Entrar con Discord/);
  assert.match(await (await n.ir("/ligar?erro=nova")).text(), /Esa cuenta se creó/, "a escolha continua valendo");
  assert.match(await (await n.ir("/ligar?erro=toString")).text(), /Algo salió mal/);
  const ingles = await mf.dispatchFetch(`${SITE}/ligar`, { headers: { "accept-language": "ja" } });
  assert.match(await ingles.text(), /lang="en"[\s\S]*Sign in with Discord/);

  assert.equal((await app("chave", { codigo: "x" }))[1].motivo, "vencido");
  assert.equal((await app("nada", {}))[1].motivo, "origem");
  assert.equal((await (await n.form("/v1/login/nada")).json()).motivo, "rota");
});
