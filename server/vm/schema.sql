CREATE TABLE chaves (
    resumo TEXT PRIMARY KEY,
    conta TEXT NOT NULL,
    criado INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX chaves_conta ON chaves(conta);
CREATE TABLE copias (
    id TEXT PRIMARY KEY,
    conta TEXT NOT NULL,
    jogo TEXT NOT NULL,
    nome TEXT NOT NULL,
    tamanho INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    -- 0 enquanto o arquivo ainda está chegando.
    pronta INTEGER NOT NULL DEFAULT 0,
    criado INTEGER NOT NULL,
    UNIQUE (conta, jogo, nome)
) WITHOUT ROWID;
CREATE INDEX copias_paradas ON copias(criado) WHERE pronta = 0;
-- Somas prontas, para não reler a tabela inteira a cada envio. '' é o total da nuvem.
CREATE TABLE uso (
    conta TEXT PRIMARY KEY,
    bytes INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;
INSERT INTO uso (conta) VALUES ('');
CREATE TRIGGER copias_entra AFTER INSERT ON copias BEGIN
    INSERT INTO uso (conta, bytes) VALUES (NEW.conta, NEW.tamanho)
        ON CONFLICT (conta) DO UPDATE SET bytes = bytes + NEW.tamanho;
    UPDATE uso SET bytes = bytes + NEW.tamanho WHERE conta = '';
END;
CREATE TRIGGER copias_sai AFTER DELETE ON copias BEGIN
    UPDATE uso SET bytes = bytes - OLD.tamanho WHERE conta IN (OLD.conta, '');
END;
CREATE TABLE envios (
    dia INTEGER NOT NULL,
    conta TEXT NOT NULL,
    quantos INTEGER NOT NULL,
    PRIMARY KEY (dia, conta)
) WITHOUT ROWID;
