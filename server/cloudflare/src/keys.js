// A chave do app: 64 letras hexadecimais. A nuvem guarda só o SHA-256 dela.

export const HEX64 = /^[0-9a-f]{64}$/;
const COMPUTADORES = 10;

export async function resumo(texto) {
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(texto));
  return [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** Libera a chave de um computador. Passando de 10 na mesma conta, a mais antiga para de valer. */
export async function ligarChave(env, chave, conta) {
  if (!HEX64.test(chave) || !/^[\w-]{1,64}$/.test(conta)) throw new Error("Chave ou conta inválida.");
  await ligarResumo(env, await resumo(chave), conta);
}

export async function ligarResumo(env, resumo, conta) {
  await env.NUVEM_DB.batch([
    env.NUVEM_DB.prepare(
      "INSERT INTO chaves (resumo, conta, criado) VALUES (?, ?, ?) ON CONFLICT (resumo) DO NOTHING",
    ).bind(resumo, conta, Date.now()),
    env.NUVEM_DB.prepare(
      `DELETE FROM chaves WHERE resumo IN
         (SELECT resumo FROM chaves WHERE conta = ? ORDER BY criado DESC LIMIT -1 OFFSET ?)`,
    ).bind(conta, COMPUTADORES),
  ]);
}

/** De qual serviço vem a foto: o escolhido, senão o Discord, senão o primeiro que a pessoa ligou. */
export const ORDEM = "e.servico = c.foto_de DESC, e.servico = 'discord' DESC, e.ligada, e.servico";

/**
 * O nome de quem está em `contas c`: o nick que a pessoa escreveu, senão o do primeiro serviço que ela ligou.
 * As ligações antigas não têm data. Nelas, o primeiro é o que deu o nome à conta quando ela foi criada.
 */
export const NOME = `COALESCE(NULLIF(c.nick, ''),
  (SELECT e.apelido FROM entradas e WHERE e.conta = c.id AND e.apelido <> ''
   ORDER BY e.ligada, e.apelido = c.nome DESC, e.servico LIMIT 1), c.nome)`;
