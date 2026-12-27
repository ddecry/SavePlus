// Apagar cópias e contas.

/** Apaga o arquivo antes da linha: se algo falhar no meio, o espaço continua contado. */
export async function apagar(env, ids) {
  for (let i = 0; i < ids.length; i += 90) {
    const parte = ids.slice(i, i + 90);
    await env.ARQUIVOS.delete(parte);
    await env.NUVEM_DB.prepare(`DELETE FROM copias WHERE id IN (${parte.map(() => "?").join()})`).bind(...parte).run();
  }
}

export async function apagarCopias(env, conta) {
  const { results } = await env.NUVEM_DB.prepare("SELECT id FROM copias WHERE conta = ?").bind(conta).all();
  await apagar(env, results.map((r) => r.id));
}

/** Desliga todos os computadores da conta. Os saves ficam. */
export async function desligarConta(env, conta) {
  await env.NUVEM_DB.prepare("DELETE FROM chaves WHERE conta = ?").bind(conta).run();
}

/** Apaga as chaves e os saves da conta. Pode repetir se falhar no meio. */
export async function apagarConta(env, conta) {
  // As chaves saem primeiro, para nada novo entrar enquanto os arquivos são apagados.
  await desligarConta(env, conta);
  await apagarCopias(env, conta);
}
