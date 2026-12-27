// Nuvem de saves do SavePlus na Cloudflare: os arquivos ficam no R2 e a lista no D1.
// A versão para VM, em Rust, atende à mesma API (veja API.md).

import { HEX64, NOME, ORDEM, ligarResumo, resumo } from "./keys.js";
import { apagar, apagarConta, apagarCopias } from "./backups.js";
import { completarSteam, login } from "./login.js";

const MB = 1024 * 1024;
const DIA = 86400;
/** Um envio que não terminou neste tempo é dado como perdido. */
const PARADO = 1200;
/** O maior nick, em letras. */
const NICK = 32;

class Erro extends Error {
  constructor(status, motivo, texto) {
    super(texto);
    this.status = status;
    // Código fixo, para o app mostrar o aviso na língua da pessoa.
    this.motivo = motivo;
  }
}

const agora = () => Math.floor(Date.now() / 1000);
const json = (dados, status = 200) => Response.json(dados, { status, headers: { "cache-control": "no-store" } });

function portador(pedido) {
  return /^Bearer (\S+)$/.exec(pedido.headers.get("authorization") ?? "")?.[1] ?? "";
}

async function contaDe(pedido, env) {
  const chave = portador(pedido);
  const achada = HEX64.test(chave)
    ? await env.NUVEM_DB.prepare("SELECT conta FROM chaves WHERE resumo = ?").bind(await resumo(chave)).first("conta")
    : null;
  if (!achada) throw new Erro(401, "desligado", "Este computador não está mais ligado à sua conta. Ligue de novo nos ajustes.");
  return achada;
}

async function exigirAdmin(pedido, env) {
  // Compara os resumos, para o tempo de resposta não revelar o segredo aos poucos.
  const certo = env.SEGREDO && (await resumo(env.SEGREDO));
  if (!certo || (await resumo(portador(pedido))) !== certo) throw new Erro(401, "segredo", "Segredo incorreto.");
}

function limites(env) {
  const n = (nome) => {
    const v = Number(env[nome]);
    if (!Number.isInteger(v) || v <= 0) throw new Error(`Ajuste inválido: ${nome}`);
    return v;
  };
  return {
    total: n("TOTAL_MB") * MB,
    conta: n("CONTA_MB") * MB,
    arquivo: n("ARQUIVO_MB") * MB,
    copias: n("COPIAS_POR_JOGO"),
    enviosDia: n("ENVIOS_POR_DIA"),
    enviosConta: n("ENVIOS_POR_CONTA"),
  };
}

function campo(url, nome, maximo) {
  const v = url.searchParams.get(nome) ?? "";
  if (!v || [...v].length > maximo || /[\u0000-\u001f\u007f]/.test(v)) throw new Erro(400, "campo_invalido", `Campo inválido: ${nome}.`);
  return v;
}

const publica = ({ id, jogo, nome, tamanho, sha256, criado }) => ({ id, jogo, nome, tamanho, sha256, criado });

/** O nome e a foto da pessoa e os serviços que ela ligou, a começar pelo que usou por último. */
async function quem(env, ctx, conta) {
  const [contas, ligados, fotos] = await env.NUVEM_DB.batch([
    env.NUVEM_DB.prepare(`SELECT ${NOME} AS nome, c.nick, c.foto_de FROM contas c WHERE c.id = ?`).bind(conta),
    env.NUVEM_DB.prepare("SELECT servico, apelido AS nome, foto FROM entradas WHERE conta = ? ORDER BY usada DESC, servico").bind(conta),
    env.NUVEM_DB.prepare(
      `SELECT e.servico, e.foto FROM entradas e JOIN contas c ON c.id = e.conta WHERE c.id = ? AND e.foto <> '' ORDER BY ${ORDEM} LIMIT 1`,
    ).bind(conta),
  ]);
  const servicos = ligados.results;
  // Quem ligou a Steam antes de a foto existir ganha a dela na próxima consulta.
  if (servicos.some((s) => s.servico === "steam" && !s.foto)) ctx.waitUntil(completarSteam(env, conta));
  return {
    nome: contas.results[0]?.nome ?? "",
    nome_escolhido: contas.results[0]?.nick ?? "",
    foto: fotos.results[0]?.foto ?? "",
    foto_de: fotos.results[0]?.servico ?? "",
    foto_escolhida: contas.results[0]?.foto_de ?? "",
    entradas: servicos.map((s) => s.servico),
    servicos,
  };
}

/** Guarda só o nome do serviço. Vazio volta para a escolha automática. */
async function escolherFoto(env, conta, servico) {
  const { meta } = await env.NUVEM_DB.prepare(
    `UPDATE contas SET foto_de = ?2 WHERE id = ?1
     AND (?2 = '' OR EXISTS (SELECT 1 FROM entradas WHERE conta = ?1 AND servico = ?2 AND foto <> ''))`,
  )
    .bind(conta, servico)
    .run();
  if (!meta.changes) throw new Erro(400, "sem_foto", "Esse serviço não tem uma foto para usar.");
}

/** O nick como a pessoa escreveu, sem espaços sobrando. `null` se tiver algo que não aparece na tela ou for longo demais. */
function limparNick(texto) {
  if (typeof texto !== "string") return null;
  const nick = texto.normalize("NFC").replace(/\p{Zs}+/gu, " ").trim();
  // Controles, letras invisíveis e pilhas de acentos, que vazam da linha.
  const estranho = /[\p{C}\p{Zl}\p{Zp}\u034f\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]|\p{M}{4}/u;
  return estranho.test(nick) || [...nick].length > NICK ? null : nick;
}

/** Vazio volta para o nome do primeiro serviço ligado. */
async function escolherNome(pedido, env, conta) {
  const tamanho = Number(pedido.headers.get("content-length") ?? NaN);
  if (!(tamanho <= 1024)) throw new Erro(413, "grande", "Pedido grande demais.");
  const nick = limparNick((await pedido.json().catch(() => null))?.nome);
  if (nick === null) throw new Erro(400, "nick_invalido", `Use até ${NICK} letras, sem caracteres invisíveis.`);
  await env.NUVEM_DB.prepare("UPDATE contas SET nick = ? WHERE id = ?").bind(nick, conta).run();
}

/** Os limites desta conta. Alguém pode ter um espaço próprio, mas nunca acima da trava geral. */
async function limitesDe(env, conta) {
  const l = limites(env);
  const proprio = await env.NUVEM_DB.prepare("SELECT limite_mb FROM contas WHERE id = ?").bind(conta).first("limite_mb");
  return { ...l, conta: proprio === null ? l.conta : Math.min(proprio * MB, l.total) };
}

async function resumoDaConta(env, conta) {
  const l = await limitesDe(env, conta);
  const usado = await env.NUVEM_DB.prepare("SELECT bytes FROM uso WHERE conta = ?").bind(conta).first("bytes");
  return { usado: usado ?? 0, limite: l.conta, limite_arquivo: l.arquivo, copias_por_jogo: l.copias };
}

async function listar(env, conta) {
  const { results } = await env.NUVEM_DB.prepare(
    "SELECT * FROM copias WHERE conta = ? AND pronta = 1 ORDER BY criado DESC, nome DESC",
  )
    .bind(conta)
    .all();
  return { copias: results.map(publica) };
}

async function contarEnvio(env, conta, l) {
  const dia = Math.floor(agora() / DIA);
  const somar = env.NUVEM_DB.prepare(
    `INSERT INTO envios (dia, conta, quantos) VALUES (?1, ?2, 1)
     ON CONFLICT (dia, conta) DO UPDATE SET quantos = quantos + 1 WHERE quantos < ?3 RETURNING quantos`,
  );
  if (!(await somar.bind(dia, conta, l.enviosConta).first())) {
    throw new Erro(429, "envios_conta", "Muitos envios hoje. A nuvem volta a aceitar amanhã.");
  }
  if (!(await somar.bind(dia, "", l.enviosDia).first())) {
    throw new Erro(503, "envios_total", "A nuvem chegou ao limite de envios de hoje. Tente de novo amanhã.");
  }
}

/** Barra vídeos, programas e outros arquivos soltos. O conteúdo do zip o app confere ao restaurar. */
async function pareceZip(env, id) {
  const inicio = await env.ARQUIVOS.get(id, { range: { offset: 0, length: 4 } });
  const b = new Uint8Array((await inicio?.arrayBuffer()) ?? 0);
  return b.length === 4 && b[0] === 0x50 && b[1] === 0x4b && b[2] === 3 && b[3] === 4;
}

async function enviar(pedido, env, url, conta) {
  const l = await limitesDe(env, conta);
  const jogo = campo(url, "jogo", 200);
  const nome = campo(url, "nome", 120);
  const sha256 = pedido.headers.get("x-sha256") ?? "";
  if (!HEX64.test(sha256)) throw new Erro(400, "sem_soma", "Falta a soma SHA-256 do arquivo.");
  const tamanho = Number(pedido.headers.get("content-length") ?? NaN);
  if (!Number.isInteger(tamanho) || tamanho <= 0) throw new Erro(411, "sem_tamanho", "Falta o tamanho do arquivo.");
  if (tamanho > l.arquivo) throw new Erro(413, "grande", `Cada cópia pode ter até ${l.arquivo / MB} MB na nuvem.`);

  const banco = env.NUVEM_DB;
  const igual = () =>
    banco.prepare("SELECT * FROM copias WHERE conta = ? AND jogo = ? AND nome = ?").bind(conta, jogo, nome).first();
  const antes = await igual();
  if (antes?.pronta) {
    if (antes.sha256 === sha256) return publica(antes);
    throw new Erro(409, "nome_usado", "Já existe outra cópia com esse nome na nuvem.");
  }
  if (antes) {
    // Pode ser outro envio ainda andando. Só um envio perdido dá lugar a este.
    if (antes.criado > agora() - PARADO) throw new Erro(409, "enviando", "Essa cópia já está sendo enviada.");
    await apagar(env, [antes.id]);
  }
  await contarEnvio(env, conta, l);

  const nova = { id: crypto.randomUUID(), jogo, nome, tamanho, sha256, criado: agora() };
  // Reserva o espaço em um comando só, para dois envios juntos não passarem do limite.
  const { meta } = await banco
    .prepare(
      `INSERT OR IGNORE INTO copias (id, conta, jogo, nome, tamanho, sha256, criado)
       SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
       WHERE COALESCE((SELECT bytes FROM uso WHERE conta = ?2), 0) + ?5 <= ?8
         AND (SELECT bytes FROM uso WHERE conta = '') + ?5 <= ?9`,
    )
    .bind(nova.id, conta, jogo, nome, tamanho, sha256, nova.criado, l.conta, l.total)
    .run();
  if (!meta.changes) {
    if (await igual()) throw new Erro(409, "enviando", "Essa cópia já está sendo enviada.");
    const { usado } = await resumoDaConta(env, conta);
    if (usado + tamanho > l.conta) throw new Erro(507, "espaco_conta", "Seu espaço na nuvem acabou. Apague cópias antigas.");
    throw new Erro(507, "espaco_total", "A nuvem do SavePlus está cheia.");
  }

  try {
    await env.ARQUIVOS.put(nova.id, pedido.body, { sha256 });
  } catch (e) {
    console.error("envio não terminou", e);
    await apagar(env, [nova.id]);
    throw new Erro(400, "incompleto", "O arquivo não chegou inteiro. Tente de novo.");
  }
  if (!(await pareceZip(env, nova.id))) {
    await apagar(env, [nova.id]);
    throw new Erro(415, "nao_zip", "A nuvem só guarda cópias .zip feitas pelo SavePlus.");
  }
  const guardada = await banco.prepare("UPDATE copias SET pronta = 1 WHERE id = ?").bind(nova.id).run();
  if (!guardada.meta.changes) {
    // A conta foi apagada durante o envio.
    await env.ARQUIVOS.delete(nova.id);
    throw new Erro(409, "apagada", "Essa cópia foi apagada durante o envio.");
  }
  const { results } = await banco
    .prepare(
      `SELECT id FROM copias WHERE conta = ? AND jogo = ? AND pronta = 1
       ORDER BY criado DESC, nome DESC LIMIT -1 OFFSET ?`,
    )
    .bind(conta, jogo, l.copias)
    .all();
  await apagar(env, results.map((r) => r.id));
  return nova;
}

async function achar(env, conta, id) {
  const c = await env.NUVEM_DB.prepare("SELECT * FROM copias WHERE id = ? AND conta = ? AND pronta = 1")
    .bind(id, conta)
    .first();
  if (!c) throw new Erro(404, "sumiu", "Essa cópia não está mais na nuvem.");
  return c;
}

async function baixar(env, conta, id) {
  const c = await achar(env, conta, id);
  const arquivo = await env.ARQUIVOS.get(c.id);
  if (!arquivo) throw new Erro(404, "sumiu", "Essa cópia não está mais na nuvem.");
  return new Response(arquivo.body, {
    headers: {
      "content-type": "application/zip",
      "content-length": String(c.tamanho),
      "x-sha256": c.sha256,
      "x-content-type-options": "nosniff",
      "cache-control": "no-store",
    },
  });
}

async function admin(pedido, env, [tipo, valor, ...resto]) {
  await exigirAdmin(pedido, env);
  const banco = env.NUVEM_DB;
  const rota = resto.length ? "" : `${pedido.method} ${tipo}`;
  if (rota === "GET uso" && valor === undefined) {
    const usado = await banco.prepare("SELECT bytes FROM uso WHERE conta = ''").first("bytes");
    const contas = await banco.prepare("SELECT COUNT(DISTINCT conta) AS n FROM chaves").first("n");
    return { usado, limite: limites(env).total, contas };
  }
  if (rota.endsWith(" chaves") && !HEX64.test(valor ?? "")) throw new Erro(400, "resumo_invalido", "O resumo da chave é inválido.");
  if (rota === "PUT chaves") {
    const { conta } = (await pedido.json().catch(() => null)) ?? {};
    if (typeof conta !== "string" || !/^[\w-]{1,64}$/.test(conta)) throw new Erro(400, "conta_invalida", "Conta inválida.");
    await ligarResumo(env, valor, conta);
    return {};
  }
  if (rota === "DELETE chaves") {
    await banco.prepare("DELETE FROM chaves WHERE resumo = ?").bind(valor).run();
    return {};
  }
  if (rota === "DELETE contas" && /^[\w-]{1,64}$/.test(valor ?? "")) {
    await apagarConta(env, valor);
    return {};
  }
  throw new Erro(404, "rota", "Esse endereço não existe.");
}

async function atender(pedido, env, ctx) {
  const url = new URL(pedido.url);
  // Antes de tudo, para um robô não gastar o banco.
  const ip = pedido.headers.get("cf-connecting-ip") ?? "";
  if (!(await env.POR_IP.limit({ key: ip })).success) {
    throw new Erro(429, "muitos_pedidos", "Muitos pedidos seguidos. Espere um minuto e tente de novo.");
  }
  const doLogin = await login(pedido, env, url);
  if (doLogin) return doLogin;
  const [versao, tipo, ...resto] = url.pathname.slice(1).split("/");
  if (versao !== "v1") throw new Erro(404, "rota", "Esse endereço não existe.");
  if (tipo === "saude" && pedido.method === "GET" && !resto.length) {
    await env.NUVEM_DB.prepare("SELECT 1").first();
    return { ok: true };
  }
  if (tipo === "admin") return admin(pedido, env, resto);
  const rota = `${pedido.method} ${tipo}${resto.length ? "/id" : ""}`;
  if (resto.length > 1) throw new Erro(404, "rota", "Esse endereço não existe.");
  const conta = await contaDe(pedido, env);
  switch (rota) {
    case "GET conta":
      return { ...(await quem(env, ctx, conta)), ...(await resumoDaConta(env, conta)) };
    case "PUT conta/id":
      if (resto[0] === "foto") await escolherFoto(env, conta, url.searchParams.get("servico") ?? "");
      else if (resto[0] === "nome") await escolherNome(pedido, env, conta);
      else break;
      return { ...(await quem(env, ctx, conta)), ...(await resumoDaConta(env, conta)) };
    case "DELETE chave":
      await env.NUVEM_DB.prepare("DELETE FROM chaves WHERE resumo = ?").bind(await resumo(portador(pedido))).run();
      return {};
    case "GET copias":
      return listar(env, conta);
    case "PUT copias":
      return enviar(pedido, env, url, conta);
    case "DELETE copias":
      await apagarCopias(env, conta);
      return {};
    case "GET copias/id":
      return baixar(env, conta, resto[0]);
    case "DELETE copias/id":
      await apagar(env, [(await achar(env, conta, resto[0])).id]);
      return {};
  }
  throw new Erro(404, "rota", "Esse endereço não existe.");
}

export default {
  async fetch(pedido, env, ctx) {
    try {
      const r = await atender(pedido, env, ctx);
      return r instanceof Response ? r : json(r);
    } catch (e) {
      if (e instanceof Erro) return json({ erro: e.message, motivo: e.motivo }, e.status);
      console.error(e);
      return json({ erro: "Algo deu errado na nuvem. Tente de novo daqui a pouco.", motivo: "interno" }, 500);
    }
  },

  async scheduled(_, env) {
    const { results } = await env.NUVEM_DB.prepare("SELECT id FROM copias WHERE pronta = 0 AND criado < ? LIMIT 900")
      .bind(agora() - PARADO)
      .all();
    await apagar(env, results.map((r) => r.id));
    await env.NUVEM_DB.prepare("DELETE FROM envios WHERE dia < ?").bind(Math.floor(agora() / DIA) - 2).run();
  },
};
