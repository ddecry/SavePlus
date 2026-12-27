// Usa a nuvem publicada como duas pessoas usariam, e apaga tudo no fim.
// Use: NUVEM=https://... SEGREDO=... node tests/no-ar.mjs
import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";

const { NUVEM, SEGREDO } = process.env;
const somar = (d) => createHash("sha256").update(d).digest("hex");
const chamar = async (chave, metodo, caminho, corpo, cabecalhos = {}) => {
  const r = await fetch(`${NUVEM}/v1/${caminho}`, { method: metodo, body: corpo, headers: { authorization: `Bearer ${chave}`, ...cabecalhos } });
  const dados = Buffer.from(await r.arrayBuffer());
  return { status: r.status, dados, json: () => JSON.parse(dados) };
};
const pessoas = ["a", "b"].map((n) => ({ conta: `teste-${n}-${randomBytes(4).toString("hex")}`, chave: randomBytes(32).toString("hex") }));
const [a, b] = pessoas;
const zip = Buffer.concat([Buffer.from("PK\x03\x04"), randomBytes(3_000_000)]);
const enviar = (p, dados, soma = somar(dados)) => chamar(p.chave, "PUT", `copias?jogo=${encodeURIComponent("Ação & Cia")}&nome=${somar(dados).slice(0, 8)}.zip`, dados, { "x-sha256": soma });

assert.equal((await fetch(`${NUVEM}/v1/saude`)).status, 200);
assert.equal((await chamar("errado", "GET", "admin/uso")).status, 401, "segredo errado");
try {
  for (const p of pessoas) assert.equal((await chamar(SEGREDO, "PUT", `admin/chaves/${somar(p.chave)}`, JSON.stringify({ conta: p.conta }))).status, 200);
  const inicio = performance.now();
  const r = await enviar(a, zip);
  assert.equal(r.status, 200, r.dados.toString());
  console.log(`envio de 3 MB: ${Math.round(performance.now() - inicio)} ms`);
  const { id } = r.json();
  assert.deepEqual((await chamar(a.chave, "GET", "copias")).json().copias.map((c) => c.id), [id]);
  assert.ok((await chamar(a.chave, "GET", `copias/${id}`)).dados.equals(zip), "volta igual");
  assert.equal((await chamar(b.chave, "GET", `copias/${id}`)).status, 404, "outra pessoa não baixa");
  assert.equal((await chamar(b.chave, "DELETE", `copias/${id}`)).status, 404, "outra pessoa não apaga");
  assert.equal((await enviar(a, Buffer.from("MZ programa"))).json().motivo, "nao_zip");
  assert.equal((await enviar(a, Buffer.concat([zip, zip]), somar("outro"))).json().motivo, "incompleto");
  assert.equal((await chamar(a.chave, "GET", "conta")).json().usado, zip.length);
  assert.equal((await chamar(randomBytes(32).toString("hex"), "GET", "copias")).status, 401, "chave inventada");
  assert.equal((await fetch(`${NUVEM}/ligar?lingua=en`)).status, 200);
} finally {
  for (const p of pessoas) assert.equal((await chamar(SEGREDO, "DELETE", `admin/contas/${p.conta}`)).status, 200);
}
assert.equal((await chamar(a.chave, "GET", "copias")).status, 401);
console.log("uso no fim:", (await chamar(SEGREDO, "GET", "admin/uso")).json());
console.log("tudo certo");
