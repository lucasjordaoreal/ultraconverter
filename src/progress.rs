/// Estrutura para acompanhamento de progresso de conversão.
#[derive(Clone, Debug)]
pub struct ConversionProgress {
    /// Status da conversão (em andamento, concluído, falhou)
    pub status: ConversionStatus,
    
    /// Porcentagem completa (0.0 - 1.0)
    pub percent_complete: f32,
    
    /// Tempo total estimado em segundos
    pub total_seconds: Option<f64>,
    
    /// Tempo processado até agora em segundos
    pub elapsed_seconds: f64,
    
    /// Velocidade atual em MB/s
    pub speed_mbps: Option<f64>,
    
    /// Tamanho do arquivo original estimado
    pub input_size_bytes: Option<u64>,
    
    /// Tamanho já processado
    pub processed_bytes: u64,
    
    /// Codificador usado
    pub video_encoder: String,
    
    /// Mensagem de status (para UI)
    pub message: String,
}

/// Estados possíveis de conversão.
#[derive(Clone, Debug)]
pub enum ConversionStatus {
    /// Conversão em andamento
    Processing(f32),  // percentual
    
    /// Falhou durante a conversão
    Failed(String),
    
    /// Concluída com sucesso
    Complete,
    
    /// Cancelada pelo usuário
    Cancelled,
}

/// Resultado da conversão assíncrona.
#[derive(Clone, Debug)]
pub struct AsyncConversionResult {
    pub video_encoder: String,
    pub used_cpu_fallback: bool,
}

/// Estado atual de uma tarefa na fila.
#[derive(Clone, Debug)]
pub enum JobStatus {
    /// A tarefa está aguardando execução
    Pending,
    
    /// A tarefa está sendo processada por um worker
    Processing(String),  // ID do worker
    
    /// Falhou com erro específico
    Failed(String),
    
    /// Concluída com sucesso
    Complete(String),    // Encodificador usado
}

/// Mensagem que será enviada para a UI.
#[derive(Clone, Debug)]
pub struct JobMessage {
    pub id: u64,
    pub status: Option<JobStatus>,
    pub message: String,
}