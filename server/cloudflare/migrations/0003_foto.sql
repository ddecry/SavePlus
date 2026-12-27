-- Endereço da foto no próprio serviço, e a última vez que a pessoa entrou por ele.
ALTER TABLE entradas ADD COLUMN foto TEXT NOT NULL DEFAULT '';
ALTER TABLE entradas ADD COLUMN usada INTEGER NOT NULL DEFAULT 0;
