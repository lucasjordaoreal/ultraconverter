# UltraConverter

Aplicativo desktop em Rust para análise e conversão de mídia. A interface usa egui/eframe e usa `ffprobe` para ler os arquivos e `ffmpeg` para convertê-los.

## Estado atual

A interface usa fundo #F5F5F5, superfícies #EDEDED, texto #121212, cinza #707070 e azul #00AEED. Uma única área de entrada aceita clique, arrastar e soltar; a fila extensa é paginada em uma janela própria. Após a conversão, um botão amarelo na linha do arquivo abre sua pasta e o seleciona. Os cinco perfis, a aceleração CPU/GPU/Automático e os ajustes técnicos ficam acessíveis sem rolagem na tela principal. O perfil MP3 extrai o áudio e o codifica a 320 kbps. O rodapé oferece destino, início e cancelamento da conversão. No modo automático, tenta um encoder de hardware compatível e recorre à CPU se a GPU não iniciar ou falhar. A opção GPU solicita codificação por hardware e mostra um erro se ela não estiver disponível para o codec escolhido.

A tipografia prioriza SF Pro, SF Compact, SF Mono e SF Rounded instaladas no sistema, sem copiar os arquivos de fonte para o projeto. Famílias ausentes usam uma alternativa próxima; botões e seletores têm transições curtas ao passar o mouse, pressionar e selecionar.

Para usar SF Pro Display localmente, coloque uma cópia licenciada de `SFProDisplay-Regular.ttf` em `fonts/` na pasta do UltraConverter. O aplicativo procura primeiro nessa pasta (e junto ao executável) e depois nas fontes instaladas do Windows. Os arquivos de fonte não são distribuídos pelo repositório.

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
