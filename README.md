# UltraConverter

Aplicativo desktop em Rust para análise e conversão de mídia. A interface usa egui/eframe; análise de contêineres e detecção de codificadores usam bindings Rust para as bibliotecas FFmpeg (libavformat/libavcodec). O projeto não executa o FFmpeg CLI.

## Estado atual

Esta primeira base contém uma interface desktop em português, seleção de arquivos e pasta de saída, fila, leitura opcional de contêineres/faixas via libavformat, perfis de saída, preferências locais e consulta opcional dos codificadores disponíveis.

O pipeline de transcodificação ainda não está implementado. O botão sinaliza esse estado com erro e não produz um arquivo falso. Pausa, retomada, execução em lote e aceleração GPU também ainda não foram implementadas. Sem o recurso `native-ffmpeg`, a interface abre, mas a análise detalhada informa que as bibliotecas nativas não estão ativadas.

## Requisitos

- Rust stable (edition 2024)
- Bibliotecas de desenvolvimento FFmpeg 7.x instaladas e acessíveis ao linker do sistema para ativar a análise nativa
- No Windows, FFmpeg compartilhado para a mesma arquitetura do aplicativo e variáveis de include/lib configuradas

## Executar

```sh
cargo run
```

Para ativar a análise e a consulta de codecs via bibliotecas libav*:

```sh
cargo run --features native-ffmpeg
```

## Estrutura

- `app`: interface e fluxo de interação
- `conversion`: contratos da conversão e adaptador do motor
- `media_probe`: análise de contêiner e faixas via libavformat
- `hardware`: consulta de codificadores disponíveis
- `queue`: fila de arquivos
- `profiles`: perfis e extensões de saída
- `settings`: preferências locais
- `logging`: caminho para diagnósticos

## Licenciamento de terceiros

As crates Rust estão listadas em `Cargo.toml` e suas licenças podem ser consultadas no registro do Cargo. O licenciamento das bibliotecas FFmpeg depende de como o FFmpeg instalado foi compilado (LGPL ou GPL, conforme componentes habilitados); distribuições do aplicativo devem documentar a configuração exata e cumprir as obrigações correspondentes.
