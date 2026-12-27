-- O serviço que a pessoa escolheu para a foto. Vazio é a escolha automática.
ALTER TABLE contas ADD COLUMN foto_de TEXT NOT NULL DEFAULT '';
-- Espaço só desta conta, em MB. Vazio segue o CONTA_MB. A trava geral vale sempre.
ALTER TABLE contas ADD COLUMN limite_mb INTEGER;
ALTER TABLE entradas ADD COLUMN ligada INTEGER NOT NULL DEFAULT 0;
-- Quem ligou o GitHub antes de a foto existir não precisa entrar de novo.
UPDATE entradas SET foto = 'https://avatars.githubusercontent.com/u/' || externo || '?s=128'
    WHERE servico = 'github' AND foto = '';
