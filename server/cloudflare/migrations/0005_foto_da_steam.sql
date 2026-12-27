-- Os outros servidores de fotos da Steam só redirecionam para este, e o app não segue desvios.
UPDATE entradas SET foto = 'https://avatars.steamstatic.com' || substr(foto, instr(foto, '.steamstatic.com') + length('.steamstatic.com'))
    WHERE servico = 'steam' AND foto LIKE 'https://avatars.%.steamstatic.com/%';
