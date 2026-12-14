#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputProfile {
    UniversalMp4,
    EditingProres,
    EditingDnxhr,
    ArchiveHevc,
    WebmAv1,
}

impl OutputProfile {
    pub const ALL: [Self; 5] = [Self::UniversalMp4, Self::EditingProres, Self::EditingDnxhr, Self::ArchiveHevc, Self::WebmAv1];
    pub fn title(self) -> &'static str { match self {
        Self::UniversalMp4 => "MP4 · H.264", Self::EditingProres => "MOV · ProRes",
        Self::EditingDnxhr => "MXF · DNxHR", Self::ArchiveHevc => "MP4 · HEVC",
        Self::WebmAv1 => "WebM · AV1",
    }}
    pub fn description(self) -> &'static str { match self {
        Self::UniversalMp4 => "Compatibilidade ampla, com vídeo H.264 e áudio AAC.",
        Self::EditingProres => "Edição profissional. Os arquivos podem ficar maiores.",
        Self::EditingDnxhr => "Fluxo profissional de edição em MXF.",
        Self::ArchiveHevc => "Boa qualidade com tamanho reduzido.",
        Self::WebmAv1 => "Formato moderno para publicação na web.",
    }}
    pub fn extension(self) -> &'static str { match self {
        Self::UniversalMp4 | Self::ArchiveHevc => "mp4", Self::EditingProres => "mov",
        Self::EditingDnxhr => "mxf", Self::WebmAv1 => "webm",
    }}
}
