-- O nick que a pessoa escreveu. Vazio é o nome do primeiro serviço que ela conectou.
ALTER TABLE contas ADD COLUMN nick TEXT NOT NULL DEFAULT '';
