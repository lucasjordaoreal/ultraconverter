#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputProfile {
    UniversalMp4,
    EditingProres,
    ArchiveHevc,
    WebmAv1,
}

impl OutputProfile {
    pub const ALL: [Self; 4] = [
        Self::UniversalMp4,
        Self::EditingProres,
        Self::ArchiveHevc,
        Self::WebmAv1,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::UniversalMp4 => "Compatibilidade universal",
            Self::EditingProres => "Edição profissional",
            Self::ArchiveHevc => "Menor tamanho",
            Self::WebmAv1 => "Web moderna",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::UniversalMp4 => {
                "MP4 · Ideal para compartilhar e usar em diferentes programas. H.264 + AAC."
            }
            Self::EditingProres => "MOV · Fluxos de edição profissional. ProRes; arquivos maiores.",
            Self::ArchiveHevc => "MP4 · Boa qualidade com arquivos menores. HEVC.",
            Self::WebmAv1 => "WebM · Otimizado para reprodução na web. AV1.",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::UniversalMp4 | Self::ArchiveHevc => "mp4",
            Self::EditingProres => "mov",
            Self::WebmAv1 => "webm",
        }
    }
}
