-- Contas e entrada pelo Discord, Google, GitHub e Steam. Os horários são em segundos.
CREATE TABLE contas (
    id TEXT PRIMARY KEY,
    nome TEXT NOT NULL,
    -- Para bloquear alguém: UPDATE contas SET bloqueada = 1 WHERE id = '...'
    bloqueada INTEGER NOT NULL DEFAULT 0,
    criado INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX contas_criado ON contas(criado);
CREATE TABLE entradas (
    servico TEXT NOT NULL,
    externo TEXT NOT NULL,
    conta TEXT NOT NULL REFERENCES contas(id) ON DELETE CASCADE,
    apelido TEXT NOT NULL,
    PRIMARY KEY (servico, externo),
    UNIQUE (conta, servico)
) WITHOUT ROWID;
CREATE TABLE sessoes (
    resumo TEXT PRIMARY KEY,
    conta TEXT NOT NULL REFERENCES contas(id) ON DELETE CASCADE,
    expira INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX sessoes_conta ON sessoes(conta);
CREATE INDEX sessoes_expira ON sessoes(expira);
-- Entradas no meio do caminho, entre sair para o serviço e voltar.
CREATE TABLE idas (
    resumo TEXT PRIMARY KEY,
    servico TEXT NOT NULL,
    verificador TEXT NOT NULL,
    codigo TEXT NOT NULL,
    -- Preenchida quando a pessoa está ligando mais um serviço à própria conta.
    conta TEXT REFERENCES contas(id) ON DELETE CASCADE,
    expira INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX idas_expira ON idas(expira);
-- Apps esperando a pessoa confirmar o código curto.
CREATE TABLE pedidos (
    resumo TEXT PRIMARY KEY,
    curto TEXT NOT NULL UNIQUE,
    aparelho TEXT NOT NULL,
    conta TEXT REFERENCES contas(id) ON DELETE CASCADE,
    expira INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX pedidos_expira ON pedidos(expira);
CREATE TRIGGER contas_bloqueia AFTER UPDATE OF bloqueada ON contas WHEN NEW.bloqueada = 1 BEGIN
    DELETE FROM chaves WHERE conta = NEW.id;
    DELETE FROM sessoes WHERE conta = NEW.id;
    DELETE FROM pedidos WHERE conta = NEW.id;
END;
