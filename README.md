# Rust-Sniffer

Visualizador de uso de disco para desktop. Varre um diretório e desenha um
treemap com zoom do seu conteúdo por tamanho.

## Executar

```sh
cargo run -- <diretório>
```

Sem argumento, varre o diretório atual. A varredura roda em segundo plano;
links simbólicos não são seguidos.

## Controles

- Clique esquerdo numa célula de diretório: entra nela.
- Clique direito em qualquer célula: sobe um nível.
- Slider de profundidade: 1 a 12 níveis renderizados.
- Cancelar: para a varredura atual.
- Passar o mouse sobre uma célula: caminho completo e tamanho.

## Compilar

```sh
cargo build --release
```

O binário é `target/release/rust-sniffer` (`rust-sniffer.exe` no Windows).

## Release

Cada push para a branch `Master` compila zips Windows x86_64 e ARM64 e
substitui a release `latest` do GitHub. A etapa de publicação é ignorada quando
o commit não é mais o topo de `Master`.

## Licença

MIT. Veja [LICENSE](LICENSE).

## Doações

Apoie o projeto: [doar via Asaas](https://www.asaas.com/000/c/rw8w776w2ta2siqz)
