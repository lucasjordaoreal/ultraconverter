# UltraConverter

Aplicativo desktop em Rust para análise e conversão de mídia. A interface usa egui/eframe e usa `ffprobe` para ler os arquivos e `ffmpeg` para convertê-los.

## Estado atual

O aplicativo oferece tema claro/escuro/sistema, seleção e arrastar/soltar arquivos, fila compacta, quatro perfis descritos por objetivo, seletor de CPU/GPU, destino de saída e painel avançado responsivo. No modo automático, tenta um encoder de hardware compatível e recorre à CPU se a GPU não iniciar ou falhar. A opção GPU solicita codificação por hardware e mostra um erro se ela não estiver disponível para o codec escolhido.

O programa procura `ffmpeg.exe` e `ffprobe.exe` no `PATH` ou lado a lado. Se estiverem em outro local, configure `FFMPEG_PATH` e `FFPROBE_PATH` com o caminho dos executáveis.

## Requisitos

- Rust stable (edition 2024)
- FFmpeg e FFprobe instalados e acessíveis no `PATH`
- Para codificação GPU, um encoder de hardware compatível com o codec e uma GPU/driver que o suporte

## Executar

```sh
cargo run
```

O executável de lançamento para Windows é gerado em `target/release/ultraconverter.exe`:

```sh
cargo build --release
```

## Estrutura

- `app`: interface e fluxo de interação
- `conversion`: contratos da conversão e adaptador do motor
- `ffmpeg_cli`: descoberta dos executáveis e codificadores
- `media_probe`: análise de contêiner e faixas via ffprobe
- `hardware`: consulta de codificadores disponíveis
- `queue`: fila de arquivos
- `profiles`: perfis e extensões de saída
- `settings`: preferências locais
- `logging`: caminho para diagnósticos

## Licenciamento de terceiros

As crates Rust estão listadas em `Cargo.toml` e suas licenças podem ser consultadas no registro do Cargo. O licenciamento das bibliotecas FFmpeg depende de como o FFmpeg instalado foi compilado (LGPL ou GPL, conforme componentes habilitados); distribuições do aplicativo devem documentar a configuração exata e cumprir as obrigações correspondentes.
