#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputProfile {
    UniversalMp4,
    EditingProres,
    ArchiveHevc,
    WebmAv1,
    AudioMp3,
}

impl OutputProfile {
    pub const ALL: [Self; 5] = [
        Self::UniversalMp4,
        Self::EditingProres,
        Self::ArchiveHevc,
        Self::WebmAv1,
        Self::AudioMp3,
    ];
    pub fn description(self) -> &'static str {
        match self {
            Self::UniversalMp4 => {
                "MP4 · Ideal para compartilhar e usar em diferentes programas. H.264 + AAC."
            }
            Self::EditingProres => "MOV · Fluxos de edição profissional. ProRes; arquivos maiores.",
            Self::ArchiveHevc => "MP4 · Boa qualidade com arquivos menores. HEVC.",
            Self::WebmAv1 => "WebM · Otimizado para reprodução na web. AV1.",
            Self::AudioMp3 => "MP3 · Áudio em alta qualidade, codificado a 320 kbps.",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::UniversalMp4 | Self::ArchiveHevc => "mp4",
            Self::EditingProres => "mov",
            Self::WebmAv1 => "webm",
            Self::AudioMp3 => "mp3",
        }
    }
}
