//! Every user-facing string of the app, in each native language. One plain
//! table: a key names the text and the macro makes both languages mandatory,
//! so a key without its English (or Portuguese) does not compile.
//! `{0}`, `{1}`… are filled by [`T::fill`].

use super::native::Native;

macro_rules! texts {
    ($($key:ident => $pt:expr, $en:expr;)*) => {
        /// A user-facing text.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum T { $($key,)* }

        impl T {
            pub const ALL: &'static [T] = &[$(T::$key,)*];

            pub fn get(self, native: Native) -> &'static str {
                match (self, native) {
                    $((T::$key, Native::PtBr) => $pt, (T::$key, Native::En) => $en,)*
                }
            }
        }
    };
}

macro_rules! lines {
    ($($key:ident => [$($pt:expr),* $(,)?], [$($en:expr),* $(,)?];)*) => {
        /// A set of lines an actor picks from.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Lines { $($key,)* }

        impl Lines {
            pub const ALL: &'static [Lines] = &[$(Lines::$key,)*];

            pub fn get(self, native: Native) -> &'static [&'static str] {
                match (self, native) {
                    $((Lines::$key, Native::PtBr) => &[$($pt),*], (Lines::$key, Native::En) => &[$($en),*],)*
                }
            }
        }
    };
}

texts! {
    // ---------------------------------------------------------------- panel
    PanelTitle => "SNOWLEARNER · PAINEL", "SNOWLEARNER · PANEL";
    PanelWindow => "Snowlearner · Painel", "Snowlearner · Panel";
    TabGame => "JOGO", "GAME";
    TabAudio => "ÁUDIO", "AUDIO";
    TabKeys => "TECLAS", "KEYS";
    TabProgress => "PROGRESSO", "PROGRESS";
    ItemNative => "Minha língua", "My language";
    ItemLanguage => "Idioma", "Learning";
    ItemCommitment => "Compromisso", "Commitment";
    ItemTopic => "Tema", "Topic";
    ItemLevel => "Nível", "Level";
    ItemPractice => "Prática", "Practice";
    ItemAnswer => "Resposta", "Answer";
    ItemGoal => "Meta diária", "Daily goal";
    ItemMode => "Tela", "Screen";
    ItemPracticeNow => "> Praticar agora", "> Practice now";
    ItemSummary => "> Resumo do dia", "> Today's recap";
    ItemPause => "Mago", "Mage";
    ItemQuit => "> Sair", "> Quit";
    ItemMic => "Microfone", "Microphone";
    ItemTestMic => "> Testar microfone", "> Test microphone";
    ItemEngine => "Motor de voz", "Voice engine";
    ItemEndpoint => "Endereço", "Address";
    ItemSttEngine => "Reconhecimento", "Recognition";
    ItemSttEndpoint => "Servidor", "Server";
    ItemSttKey => "Chave", "Key";
    ItemName => "Nome", "Name";
    ItemVoiceNative => "Minha voz", "My voice";
    ItemVoiceLearning => "Voz do idioma", "Learning voice";
    ItemTestVoices => "> Testar vozes", "> Test voices";
    ItemSpeaker => "Voz sai em", "Voice plays on";
    ItemReplayVoice => "Ouvir minha resposta", "Hear my answer";
    ItemSoundEffects => "Efeitos sonoros", "Sound effects";
    ItemAmbient => "Escutar o computador", "Listen to the computer";
    ItemAmbientDevice => "Escuta a saída", "Listens to";
    ItemAmbientEngine => "Quem transcreve", "Who transcribes";
    AmbientOn => "ligado", "on";
    AmbientOff => "desligado", "off";
    AmbientNote => "Guarda as palavras do que está tocando. Começa sempre desligado.",
        "Keeps the words of what is playing. It always starts off.";
    AmbientServerNote => "Para usar um servidor, ponha ambient_key (Groq) ou ambient_url na config.",
        "To use a server, set ambient_key (Groq) or ambient_url in the config.";
    Yes => "Sim", "Yes";
    No => "Não", "No";
    ItemKeyPractice => "Praticar", "Practice";
    ItemKeyAssist => "Ajuda na frase", "Help with a phrase";
    ItemKeyRecap => "Resumo do dia", "Today's recap";
    ItemKeyPanel => "Painel", "Panel";
    ItemKeyGrab => "Mão mágica", "Magic hand";
    ItemKeyProgress => "Progresso", "Progress";
    ItemKeyAmbient => "Escutar o PC", "Listen to the PC";
    ItemKeyFlashcard => "Carta de palavra", "Word card";
    ItemFlashcard => "> Carta de palavra", "> Word card";
    KeyTaken => "{0} (em uso)", "{0} (in use)";
    KeysHelp => "(em uso): outro programa já tem esse atalho. Enter lista as teclas livres pra trocar.",
        "(in use): another program already has that hotkey. Enter lists the free keys to switch to.";
    KeyTakenToast => "{0} já é de outro programa. Escolha outra tecla no painel.",
        "{0} belongs to another program. Pick another key in the panel.";
    KeySetToast => "Atalho trocado: {0}", "Hotkey changed: {0}";
    KeyDesktopToast => "Atalho salvo. Rode snowlearner setup pra registrar no desktop.",
        "Hotkey saved. Run snowlearner setup to register it with the desktop.";
    AllTopicsShort => "todos", "all";
    TopicsCount => "{0} temas", "{0} topics";
    PickerFooter => "↑↓ Enter: escolher  Esc: voltar", "↑↓ Enter: pick  Esc: back";
    ChecklistFooter => "↑↓ Enter: marcar  Esc: pronto", "↑↓ Enter: tick  Esc: done";
    ChecklistNoneIsAll => "nenhum = todos", "none = all";
    ColumnPhrases => "frases", "phrases";
    ColumnQuestions => "perguntas", "questions";
    TickedTopics => "temas marcados", "ticked topics";
    LevelBeginner => "pré-A1 · iniciante", "pre-A1 · beginner";
    LevelUpTo => "até {0}", "up to {0}";
    PracticeAuto => "automático", "automatic";
    PracticeRepeat => "repetir", "repeat";
    PracticeRecall => "de memória", "from memory";
    ItemExercise => "Exercício", "Exercise";
    ExercisePhrases => "frases", "phrases";
    ExerciseQuestions => "perguntas", "questions";
    ExerciseDialogues => "diálogos", "dialogues";
    ItemDialogueTurns => "Diálogo", "Dialogue";
    DialogueTurns => "{0} perguntas", "{0} questions";
    DialogueTurnsRandom => "aleatório, {0} a {1}", "random, {0} to {1}";
    GoalPhrases => "{0} frases", "{0} phrases";
    ModeAuto => "auto*", "auto*";
    ModeWindow => "janela*", "window*";
    ModeOverlay => "sobre a tela*", "over the screen*";
    Paused => "pausado", "paused";
    Active => "ativo", "active";
    SystemDefault => "padrão do sistema", "system default";
    EngineSystem => "sistema", "system";
    EngineCommand => "comando", "command";
    VoiceAuto => "automática", "automatic";
    VoiceAutoUses => "Automática, usa {0}", "Automatic, uses {0}";
    VoiceFemale => "voz feminina", "female voice";
    VoiceMale => "voz masculina", "male voice";
    VoiceOld => ", versão antiga", ", old version";
    AddressSaved => "Endereço salvo. Enter: testar as vozes.", "Address saved. Enter: test the voices.";
    AddressInvalid => "Endereço inválido: use http://IP:porta/v1", "Invalid address: use http://IP:port/v1";
    AddressTyping => "Digite o endereço · Enter salva · Esc cancela", "Type the address · Enter saves · Esc cancels";
    SttLocal => "neste computador", "this computer";
    SttOpenai => "servidor OpenAI", "OpenAI server";
    SttAsr => "servidor ASR", "ASR server";
    SttGroq => "Groq (nuvem)", "Groq (cloud)";
    KeyNone => "nenhuma", "none";
    KeyTyping => "Cole a chave (Ctrl+V) · Enter salva · Esc cancela", "Paste the key (Ctrl+V) · Enter saves · Esc cancels";
    KeyInvalid => "Chave inválida: ela não tem espaços.", "Invalid key: a key has no spaces.";
    KeyChecking => "Conferindo a chave...", "Checking the key...";
    KeyWorks => "✓ Chave aceita. Enter: testar o microfone.", "✓ Key accepted. Enter: test the microphone.";
    KeyRemoved => "Chave apagada.", "Key removed.";
    NameNone => "nenhum", "none";
    NameAsk => "Digite seu primeiro nome · Esc pula", "Type your first name · Esc skips";
    NameTyping => "Digite o nome · Enter salva", "Type the name · Enter saves";
    NameSaved => "Nome salvo: a entrevista chama você por ele.", "Name saved: the interview calls you by it.";
    NameRemoved => "Nome apagado.", "Name removed.";
    NameInvalid => "Nome inválido: até 24 letras", "Invalid name: up to 24 letters";
    PasteFailed => "Não deu para colar: {0}", "Could not paste: {0}";
    SttKeyMissing => "O Groq precisa de uma chave: cole aqui (Ctrl+V).", "Groq needs a key: paste it here (Ctrl+V).";
    SttKeyRefused => "Chave recusada pelo servidor de reconhecimento.", "The recognition server refused the key.";
    SttLimited => "Limite do Groq atingido por agora. Tente mais tarde.", "Groq's limit is reached for now. Try again later.";
    AddressNone => "nenhum", "none";
    SttAddressSaved => "Endereço salvo. Enter: testar o microfone.", "Address saved. Enter: test the microphone.";
    SttAddressInvalid => "Endereço inválido: use http://IP:porta", "Invalid address: use http://IP:port";
    SaySomething => "fale algo…", "say something…";
    PanelFooter => "*ao reiniciar ↑↓←→ Enter Tab:aba Esc", "*on restart ↑↓←→ Enter Tab:tab Esc";
    ProgressFooter => "Tab: aba  Esc: fechar", "Tab: tab  Esc: close";
    Loading => "Carregando...", "Loading...";
    ProgressHead => "Sabe {0} de {1} ({2}%) · aprendendo {3}", "Know {0} of {1} ({2}%) · learning {3}";
    KnowsAll => "Você já sabe tudo desta seleção!", "You already know everything here!";
    LearningNow => "Aprendendo agora:", "Learning now:";
    NextUp => "Depois: {0}", "Next: {0}";
    ProgressReport => "Progresso em {0}: {1} de {2} sabidas ({3}%), {4} aprendendo",
        "Progress in {0}: {1} of {2} known ({3}%), {4} learning";
    StageNow => "Etapa atual: {0}", "Current stage: {0}";
    ByTopic => "Por tema:", "By topic:";
    QuestionsByTopic => "Perguntas por tema:", "Questions by topic:";
    QuestionsRow => "{0} conquistadas · {1} em revisão · de {2}", "{0} conquered · {1} in review · of {2}";
    QuestionsPanelHead => "Conquistadas {0} · em revisão {1}", "Conquered {0} · in review {1}";
    MoreTopics => "+{0} temas", "+{0} topics";
    StreakDays => "Sequência: {0} dias", "Streak: {0} days";
    StreakOneDay => "Sequência: 1 dia", "Streak: 1 day";
    StreakKeep => "{0} · pratique hoje", "{0} · practice today";
    HudStreakDays => "{0} dias", "{0} days";
    HudStreakOneDay => "1 dia", "1 day";
    Today => "Hoje: {0}/{1}  ·  combo x{2}", "Today: {0}/{1}  ·  combo x{2}";
    TestListening => "Ouvindo... fale uma frase em voz alta.", "Listening... say a phrase out loud.";
    TestPlaying => "Tocando as duas vozes...", "Playing both voices...";
    TestThinking => "Analisando...", "Checking...";
    TestHeard => "✓ Ouvi: \"{0}\"", "✓ I heard: \"{0}\"";
    TestNothing => "Não ouvi nada. Confira o microfone escolhido e o volume.",
        "I heard nothing. Check the chosen microphone and the volume.";
    TestError => "Erro: {0}", "Error: {0}";
    TestVoicesDone => "✓ Vozes tocadas. Troque em Minha voz / Voz do idioma.",
        "✓ Voices played. Change them in My voice / Learning voice.";
    // ---------------------------------------------------------------- commitment
    CommitChill => "Tranquilo", "Easy";
    CommitSteady => "Constante", "Steady";
    CommitCommitted => "Comprometido", "Committed";
    CommitRelentless => "Implacável", "Relentless";
    // ---------------------------------------------------------------- answer tiers
    AnswerAll => "todas", "all";
    AnswerShort => "curta", "short";
    AnswerComplete => "completa", "complete";
    AnswerPolished => "polida", "polished";
    // ---------------------------------------------------------------- path stages
    StageWord => "palavra", "word";
    StageChunk => "expressão", "chunk";
    StagePhrase => "frase", "phrase";
    StageWords => "palavras", "words";
    StageChunks => "expressões", "chunks";
    StagePhrases => "frases", "phrases";
    WelcomeWords => "Primeiras palavras!", "First words!";
    WelcomeChunks => "Nova etapa: expressões! Agora você junta palavras.", "New stage: chunks! Now you put words together.";
    WelcomePhrases => "Nova etapa: frases! Você já monta frases inteiras.", "New stage: phrases! You build whole sentences now.";
    // ---------------------------------------------------------------- deck cues
    // Ends a situation in the repeat cue: "You walk in. Say: Hola."
    CueSay => "Diga:", "Say:";
    CueRepeat => "Repita:", "Repeat:";
    // Labels the question above "Diga:" on a pre-A1 question screen (#323).
    QuestionLabel => "Pergunta:", "Question:";
    // Recall cue: the meaning, asked in the target language.
    RecallAsk => "Diga em {0}: \"{1}\"", "Say in {0}: \"{1}\"";
    // ---------------------------------------------------------------- lesson
    TipHotkey => "Aperte {0} e fale uma frase pra me esquentar!", "Press {0} and say a phrase to warm me up!";
    TipFreeze => "Se a neve subir demais eu congelo! {0} e fale!", "If the snow gets too deep I freeze! {0} and speak!";
    TipRecap => "No fim do dia eu leio tudo o que você praticou ({0}).", "At the end of the day I read back all you practiced ({0}).";
    TipSun => "Acerte {0} seguidas e o sol aparece!", "Get {0} in a row and the sun comes out!";
    TipAssist => "Travou? Diga \"{0}\" que eu mostro como se fala!", "Stuck? Say \"{0}\" and I'll show you how it goes!";
    TipPrefix => "Dica: {0}", "Tip: {0}";
    TagRepeat => "repita", "repeat";
    TagRecall => "de memória", "from memory";
    TagQuestion => "pergunta", "question";
    NoQuestions => "Nenhuma pergunta com esse tema/nível. Mude no menu.",
        "No question with this topic/level. Change it in the panel.";
    ListenQuestion => "Ouça a pergunta e responda em {0}", "Listen to the question and answer in {0}";
    QuestionBox => "caixa {0} → {1} · {2}", "box {0} → {1} · {2}";
    ReturnsToday => "volta hoje", "back today";
    ReturnsTomorrow => "volta amanhã", "back tomorrow";
    ReturnsInDays => "volta em {0} dias", "back in {0} days";
    Conquered => "Conquistada! {0}", "Conquered! {0}";
    DialogueStart => "Diálogo: {0}", "Dialogue: {0}";
    DialogueTag => "diálogo {0}/{1}", "dialogue {0}/{1}";
    DialoguesRow => "Diálogos: {0} trancados · {1} guiados · {2} de memória · {3} conquistados",
        "Dialogues: {0} locked · {1} guided · {2} from memory · {3} conquered";
    ReportDialogue => "diálogo {0}", "dialogue {0}";
    DialogueDone => "Diálogo concluído!", "Dialogue complete!";
    DialogueScore => "Diálogo concluído: {0} de {1} certas.", "Dialogue complete: {0} of {1} right.";
    DialogueAgain => "Diálogo concluído. Ele volta para você treinar de novo.",
        "Dialogue done. It comes back for another go.";
    QuestionsToday => "Hoje: {0} para revisar, {1} novas", "Today: {0} to review, {1} new";
    LevelPreA1 => "pré-A1", "pre-A1";
    ItemLevelUp => "Subir de nível?", "Move up a level?";
    LevelUpYes => "sim → {0}", "yes → {0}";
    LevelUpNotNow => "agora não", "not now";
    LevelUpLater => "Tudo bem! Pergunto de novo em {0} dias.", "Alright! I'll ask again in {0} days.";
    LevelUpToast => "Você reforçou bem o {0}! Quer subir para {1}? Veja no painel.",
        "You've reinforced {0} well! Move up to {1}? See the panel.";
    LevelUpFaster => "Bora pro {0}? A voz fica um pouco mais rápida!",
        "Ready for {0}? The voice gets a little faster!";
    LevelUpHeard => "Bora pro {0}? A pergunta passa a ser só ouvida!",
        "Ready for {0}? The question is only heard from now on!";
    LevelUpLonger => "Bora pro {0}? As respostas ficam mais longas!", "Ready for {0}? The answers get longer!";
    AllTopics => "todos os temas", "all topics";
    PausedToast => "Em pausa: botão direito no orbe (ou P) para voltar", "Paused: right-click the orb (or P) to come back";
    Analyzing => "Ok, analisando...", "Ok, checking...";
    NoPhrases => "Nenhuma frase com esse tema/nível. Mude no menu.", "No phrase with this topic/level. Change it in the panel.";
    FooterDone => "Terminou? {0} · Esc: cancelar", "Done? {0} · Esc: cancel";
    FooterConfirm => "Fale em voz alta e aperte {0} para confirmar", "Say it out loud and press {0} to confirm";
    // The help key, after what the footer already says (#461).
    FooterAssist => "{0}: ajuda", "{0}: help";
    VoiceUnavailable => "Voz indisponível: {0}", "Voice unavailable: {0}";
    // Why a line goes unread: the engine has no voice in its language (#587).
    NoVoiceFor => "nenhuma voz em {0} encontrada; instale uma no sistema", "no {0} voice found; install one on your system";
    MicUnavailable => "Microfone/reconhecimento indisponível: {0}", "Microphone/recognition unavailable: {0}";
    MageHeardNothing => "Hã? Não ouvi nada!", "Huh? I heard nothing!";
    MageSayAgain => "Hã? Fala de novo!", "Huh? Say it again!";
    CutIn => "Não contou: você começou a falar antes de o microfone abrir. Espere a pergunta terminar.", "Not counted: you started speaking before the mic opened. Let the question finish first.";
    Silence => "(silêncio)", "(silence)";
    FooterSilence => "{0} ou clique no orbe para tentar de novo · fecha em {1} s",
        "{0} or click the orb to try again · closes in {1} s";
    FooterSilenceOrb => "Clique no orbe para tentar de novo · fecha em {0} s", "Click the orb to try again · closes in {0} s";
    Learned => "Aprendeu: {0}", "Learned: {0}";
    StageFirst => "{0} Primeira: {1}", "{0} First: {1}";
    NewItem => "{0} · Nova {1}: {2}", "{0} · New {1}: {2}";
    FooterNext => "{0}: próxima frase", "{0}: next phrase";
    FooterNextTurn => "{0}: próxima pergunta já · ela vem sozinha", "{0}: next question now · it comes by itself";
    FooterLastTurn => "{0}: encerrar o diálogo", "{0}: end the dialogue";
    AnswerCounted => "Resposta {0}! · ", "Answer: {0}! · ";
    RetryRecall => "Era assim: ouça e repita...", "It goes like this: listen and repeat...";
    RetryRepeat => "Ouça de novo...", "Listen again...";
    Attempt => "Tentativa {0}/{1}. {2}", "Try {0}/{1}. {2}";
    ChooseOne => "Escolha só uma opção, ex.: {0}", "Pick just one option, e.g. {0}";
    GiveUp => "Tudo bem, vamos praticar outra depois!", "That's ok, we'll practice another one later!";
    ComboSun => "COMBO x{0}! O SOL APARECEU!", "COMBO x{0}! THE SUN IS OUT!";
    ComboComet => "COMBO x{0}! UM COMETA!", "COMBO x{0}! A COMET!";
    GoalToast => "META DO DIA: {0} frases! Mandou bem!", "DAILY GOAL: {0} phrases! Well done!";
    GoalWarrior => "Meta do dia batida! Tô quentinho!", "Daily goal done! I'm nice and warm!";
    MageIdle => "Ninguém vai me enfrentar? Hahaha!", "Nobody dares to face me? Hahaha!";
    WarriorIdle => "Hora de praticar! Aperte {0}", "Time to practice! Press {0}";
    ToastIdle => "O mago está vencendo... {0} para enfrentar!", "The mage is winning... {0} to fight back!";
    RecapNone => "Hoje você ainda não praticou nenhuma frase. O guerreiro está com frio!",
        "You haven't practiced any phrase today. The warrior is cold!";
    RecapOne => "Resumo de hoje: você praticou uma frase.", "Today's recap: you practiced one phrase.";
    RecapMany => "Resumo de hoje: você praticou {0} frases.", "Today's recap: you practiced {0} phrases.";
    RecapTitle => "RESUMO DE HOJE · {0}", "TODAY'S RECAP · {0}";
    // chrono format of the day in the recap title.
    RecapDate => "%d/%m", "%b %d";
    RecapFooter => "{0} de {1} frases acertadas · meta {2}", "{0} of {1} phrases right · goal {2}";
    TopicDropped => "Sem {0} nesse nível.", "No {0} at this level.";
    // ---------------------------------------------------------------- caption
    StatusSpeaking => "OUÇA", "LISTEN";
    StatusListening => "FALE AGORA", "SPEAK NOW";
    StatusThinking => "PENSANDO", "THINKING";
    StatusPassed => "ACERTOU!", "RIGHT!";
    StatusFailed => "QUASE! TENTE DE NOVO", "ALMOST! TRY AGAIN";
    StatusSilent => "NÃO OUVI NADA", "I HEARD NOTHING";
    StatusConfirm => "FALE E CONFIRME", "SAY IT AND CONFIRM";
    Heard => "Ouvi: \"{0}\"", "I heard: \"{0}\"";
    HeardInstead => "Ouvi \"{0}\" no lugar de \"{1}\"", "I heard \"{0}\" instead of \"{1}\"";
    // The help card: an approximate pronunciation, next to the audio (#461).
    Respelling => "Soa mais ou menos: {0}", "Sounds roughly like: {0}";
    Speaking => "falando", "speaking";
    // ---------------------------------------------------------------- app
    PauseOn => "Mago pausado. Bom foco!", "Mage paused. Stay focused!";
    PauseOff => "O mago voltou!", "The mage is back!";
    DeckUnavailable => "Deck indisponível: {0}", "Deck unavailable: {0}";
    LessonsReloaded => "Lições recarregadas.", "Lessons reloaded.";
    // new lessons card (#622)
    NewLessonsWindow => "Snowlearner · Lições novas", "Snowlearner · New lessons";
    NewLessonsTitle => "LIÇÕES NOVAS", "NEW LESSONS";
    NewLessonsCount => "{0} lições · {1}", "{0} lessons · {1}";
    NewLessonsMore => "e mais {0} conjuntos", "and {0} more sets";
    NewLessonsPractice => "Praticar agora", "Practice now";
    PracticingSet => "Praticando: {0}", "Practicing: {0}";
    PracticingHint => "Só estas lições, até você voltar.", "Only these lessons, until you go back.";
    BackToMyTopics => "Meus temas", "My topics";
    BackToMyTopicsToast => "De volta aos seus temas.", "Back to your topics.";
    YourLessons => "Suas lições", "Your lessons";
    SetNothingAtLevel => "Suas lições não têm nada no {0}: suba o nível no painel.", "Your lessons have nothing at {0}: raise the level in the panel.";
    // my lessons in the panel (#623)
    ItemMyLessons => "Minhas lições", "My lessons";
    MyLessonsNone => "nenhuma", "none";
    MyLessonsCount => "{0} conjuntos", "{0} sets";
    MyLessonsStart => "Copiar o comando que cria lições", "Copy the command that makes lessons";
    MyLessonsEmpty => "Lições do tema que você quiser, feitas pelo seu agente de IA: cole o comando nele.", "Lessons on any theme you like, made by your AI agent: paste the command into it.";
    MyLessonsHint => "Os números: aprendidas/lições. Desligado fica guardado, fora das lições.", "The numbers: learned/lessons. Off is kept, out of your lessons.";
    MyLessonsFooter => "Enter: abrir  ←→: ligar  Esc: voltar", "Enter: open  ←→: on/off  Esc: back";
    MyLessonsTurnOff => "Desligar", "Turn off";
    MyLessonsTurnOn => "Ligar", "Turn on";
    MyLessonsShare => "Compartilhar", "Share";
    MyLessonsDelete => "Apagar", "Delete";
    MyLessonsShareHint => "Compartilhar copia o caminho do arquivo: envie o arquivo a quem quiser.", "Share copies the file's path: send the file to anyone.";
    MyLessonsShared => "Caminho copiado. Envie o arquivo; quem recebe roda: snowlearner pack add <arquivo>", "Path copied. Send the file; whoever gets it runs: snowlearner pack add <file>";
    MyLessonsDeleteAsk => "Apagar {0}?", "Delete {0}?";
    MyLessonsDeleteYes => "Sim, apagar", "Yes, delete";
    MyLessonsDeleteNo => "Não", "No";
    MyLessonsDeleteHint => "O que você aprendeu fica: se adicionar de novo, o progresso volta.", "What you learned stays: add it again and your progress is back.";
    MyLessonsDeleted => "{0}: apagado.", "{0}: deleted.";
    MyLessonsTurnedOff => "{0}: desligado.", "{0}: off.";
    MyLessonsTurnedOn => "{0}: ligado.", "{0}: on.";
    MyLessonsPasteInAgent => "Copiado: /snowlearner-lessons. Cole no seu agente de IA (Claude Code) e responda.", "Copied: /snowlearner-lessons. Paste it into your AI agent (Claude Code) and answer.";
    MyLessonsInstallFirst => "Copiado: snowlearner skill install. Rode no terminal; depois digite /snowlearner-lessons no seu agente.", "Copied: snowlearner skill install. Run it in a terminal; then type /snowlearner-lessons in your agent.";
    MyLessonsFailed => "Não deu: {0}", "That failed: {0}";

    // ---------------------------------------------------------------- lesson sets (#620)
    PackLessonPrefix => "Lição {0} ({1}): ", "Lesson {0} ({1}): ";
    PackFieldAsk => "a pergunta", "the question";
    PackFieldSay => "a resposta", "the answer";
    PackFieldShort => "a forma curta", "the short form";
    PackFieldPolished => "a forma educada", "the polished form";
    PackFormat => "não é um conjunto de lições válido: {0}", "not a valid lesson set: {0}";
    PackBadId => "o id \"{0}\" não serve: use letras minúsculas sem acento, números e '-'.", "the id \"{0}\" won't do: use lowercase letters, digits and '-'.";
    PackFileName => "o arquivo precisa se chamar {0}.", "the file must be named {0}.";
    PackNotANative => "\"{0}\" não é uma língua do app: use native = \"pt-BR\" ou \"en\".", "\"{0}\" is not a language of the app: use native = \"pt-BR\" or \"en\".";
    PackOwnLanguage => "o conjunto ensina a língua em que está escrito.", "the set teaches the language it is written in.";
    PackTooMany => "{0} lições: um conjunto tem no máximo {1}. Divida em dois.", "{0} lessons: a set holds at most {1}. Split it in two.";
    PackTitleTooLong => "o título tem {0} letras; cabem {1}. Encurte.", "the title has {0} characters; {1} fit. Shorten it.";
    PackTopicTooLong => "o tema \"{0}\" tem {1} letras; cabem {2}. Encurte.", "the topic \"{0}\" has {1} characters; {2} fit. Shorten it.";
    PackBuiltinTopic => "o tema \"{0}\" já existe no app: dê ao conjunto um tema próprio.", "the topic \"{0}\" already exists in the app: give the set its own.";
    PackMissingLevel => "falta o nível (level). Toda lição precisa de um.", "no level. Every lesson needs one.";
    PackOversize => "`oversize` é só para lições do app. Encurte a lição.", "`oversize` is only for the app's own lessons. Shorten the lesson.";
    PackOverCap => "{0} tem {1} palavras; no {2} cabem {3}. Encurte.", "{0} has {1} words; {2} allows {3}. Shorten it.";
    PackGlyphs => "o campo {0} tem letras que o app não desenha. Use letras comuns.", "the field {0} has letters the app can't draw. Use plain letters.";
    PackForAnotherNative => "escrito para quem fala {0}: não aparece para você.", "written for {0} speakers: it won't show for you.";
    PackForAnotherLanguage => "ensina {0}, não o idioma que você está aprendendo.", "teaches {0}, not the language you're learning.";
    PackDuplicateInSet => "repete uma lição anterior deste conjunto; fica de fora.", "repeats an earlier lesson of this set; left out.";
    PackDuplicateOfDeck => "as lições do app já ensinam isso; fica de fora.", "the app's lessons already teach it; left out.";
    PackDuplicateOfSet => "o conjunto \"{0}\" já ensina isso; fica de fora.", "the set \"{0}\" already teaches it; left out.";
    PackOverQuestionCap => "{0} tem {1} palavras; numa pergunta do {2} cabem {3}. Fica de fora.", "{0} has {1} words; a question at {2} allows {3}. Left out.";
    PackTopicRenamed => "\"{0}\" agora é um tema do app: as lições deste conjunto estão em \"{1}\".", "\"{0}\" is now one of the app's topics: this set's lessons are under \"{1}\".";
    PackNoFirstWords => "nenhuma lição PRE-A1: quem começa do zero não recebe nada deste conjunto.", "no PRE-A1 lessons: someone starting from zero gets none of it.";
    PackCheckOk => "Tudo certo: {0} lições prontas.", "All good: {0} lessons ready.";
    PackCheckRefused => "Assim o conjunto não entra. Corrija os pontos acima.", "As it is, the set won't load. Fix the points above.";
    PackRefused => "O conjunto não foi adicionado. Corrija os pontos acima e tente de novo.", "The set was not added. Fix the points above and try again.";
    PackAlreadyInstalled => "Você já tem o conjunto \"{0}\". Para trocar pelo novo, rode de novo com --replace.", "You already have the set \"{0}\". To swap in the new one, run again with --replace.";
    PackAdded => "Adicionado: {0} ({1} → {2}), {3} lições.", "Added: {0} ({1} → {2}), {3} lessons.";
    PackShare => "Para compartilhar: snowlearner pack add {0}", "To share: snowlearner pack add {0}";
    PackAppReloaded => "O app já mostra as lições.", "The app already shows the lessons.";
    PackAppNotRunning => "O app não está aberto: as lições aparecem quando ele abrir.", "The app isn't open: the lessons show when it starts.";
    PackRemoved => "Removido: {0}. Seu progresso fica guardado.", "Removed: {0}. Your progress is kept.";
    PackDraftRemoved => "Rascunho removido: {0}.", "Draft removed: {0}.";
    PackNotFound => "Nenhum conjunto \"{0}\". Veja os seus com: snowlearner pack list", "No set \"{0}\". See yours with: snowlearner pack list";
    // pack from a link (#624)
    PackLinkFound => "No link: {0} ({1} → {2}), {3} lições.", "At the link: {0} ({1} → {2}), {3} lessons.";
    PackLinkNotHttps => "Só links https são aceitos: {0}", "Only https links are accepted: {0}";
    PackLinkPrivateHost => "Esse link aponta para este computador ou a rede local ({0}); só links da internet são aceitos.", "That link points to this computer or the local network ({0}); only internet links are accepted.";
    PackLinkTooManyRedirects => "O link redireciona vezes demais (mais de {0}).", "The link redirects too many times (more than {0}).";
    PackLinkTooBig => "O arquivo do link passa de {0} KB; um conjunto é bem menor.", "The file at the link is over {0} KB; a set is much smaller.";
    PackLinkNotText => "O link não traz um arquivo de texto.", "The link doesn't hold a text file.";
    PackLinkFailed => "Não deu para baixar o link: {0}", "Couldn't download the link: {0}";
    PackDraftNotFound => "Nenhum rascunho \"{0}\". Veja os seus com: snowlearner pack list", "No draft \"{0}\". See yours with: snowlearner pack list";
    PackListNone => "Nenhum conjunto de lições ainda. Crie um com /snowlearner-lessons no seu agente.", "No lesson sets yet. Make one with /snowlearner-lessons in your agent.";
    PackListHeading => "Minhas lições:", "My lessons:";
    PackListOff => " · desligado no painel", " · off in the panel";
    PackListLine => "{0} [{1}] {2} → {3}: {4} lições ({5})", "{0} [{1}] {2} → {3}: {4} lessons ({5})";
    PackListNotLoaded => "não carregado: {0}", "not loaded: {0}";
    PackListOther => "Para outros idiomas:", "For other languages:";
    PackListDrafts => "Rascunhos:", "Drafts:";
    PackListDraft => "{0}: {1} (parou em: {2})", "{0}: {1} (stopped at: {2})";
    PackDraftBroken => "{0}: rascunho ilegível", "{0}: unreadable draft";
    PackContext => "Aprendendo {0}, sua língua {1}, até {2}. Conjuntos: {3}. Rascunhos: {4}. Detalhes: --json", "Learning {0}, your language {1}, up to {2}. Sets: {3}. Drafts: {4}. Details: --json";
    CommitmentToast => "Compromisso: {0}", "Commitment: {0}";
    ModeRestart => "Modo de tela muda ao reiniciar o Snowlearner", "The screen mode changes when Snowlearner restarts";
    VoiceToast => "Voz: {0}", "Voice: {0}";
    NativeToast => "Minha língua: português · aprendendo {0}", "My language: English · learning {0}";
    Welcome => "Snowlearner · {0} · ajuda/painel: {1}", "Snowlearner · {0} · help/panel: {1}";
    CheatPractice => "praticar / terminei", "practice / done";
    CheatAssist => "ajuda na frase", "help with the phrase";
    CheatPanel => "painel", "panel";
    CheatRecap => "resumo do dia", "today's recap";
    CheatHand => "mão mágica", "magic hand";
    CheatProgress => "progresso", "progress";
    CheatAmbient => "escutar o computador", "listen to the computer";
    CheatFlashcard => "carta de palavra", "word card";
    CheatFooter => "Orbe: clique pratica · Ctrl+clique painel · Shift+clique carta · direito pausa",
        "Orb: click practices · Ctrl+click panel · Shift+click card · right pauses";
    // The sign while ambient listening is on (#462).
    AmbientOpening => "Abrindo o som do computador...", "Opening the computer's sound...";
    AmbientHearing => "Escutando: {0}", "Listening to: {0}";
    AmbientSends => "O áudio sai daqui: {0} · {1} min", "Audio leaves this PC: {0} · {1} min";
    AmbientCannotHear => "Não consigo escutar o som do computador", "I can't hear the computer's sound";
    AmbientNoModel => "Falta o modelo: snowlearner model download", "No speech model: snowlearner model download";
    AmbientKeyMissing => "O Groq precisa de ambient_key na config", "Groq needs ambient_key in the config";
    AmbientKeyRefused => "O servidor recusou a chave (ambient_key)", "The server refused the key (ambient_key)";
    AmbientLimited => "O servidor chegou no limite. Sigo tentando.", "The server's limit is reached. I keep trying.";
    AmbientFailed => "A transcrição falhou. Sigo tentando.", "Transcription failed. I keep trying.";
    AmbientStopped => "Parei de escutar o computador.", "I stopped listening to the computer.";
    AmbientWordsTitle => "Palavras e expressões ouvidas em {0}: {1}", "Words and expressions heard in {0}: {1}";
    AmbientWordsNone => "Nenhuma palavra ouvida ainda. Ligue com {0} enquanto algo toca no computador.",
        "No word heard yet. Turn it on with {0} while something plays on the computer.";
    AmbientWordsOnce => "Ouvidas uma vez só (podem ser engano do reconhecimento):",
        "Heard only once (the recognizer may be wrong):";
    AmbientWordsNoMeaning => "(sem significado)", "(no meaning found)";
    AmbientWordsCredit => "Significados: WikDict e Wiktionary (CC BY-SA 4.0).",
        "Meanings: WikDict and Wiktionary (CC BY-SA 4.0).";
    AmbientWordsServerFailed => "O servidor de tradução não ajudou desta vez ({0}).",
        "The translation server did not help this time ({0}).";
    AmbientWordsKnown => "{0} que você já sabe das lições ficaram de fora.",
        "{0} you already know from the lessons were left out.";
    // lesson-set skill (#621)
    SkillInstalled => "Pronto: a entrevista de lições está em {0}.",
        "Done: the lessons interview is at {0}.";
    SkillUpdated => "Atualizei a entrevista de lições em {0}.",
        "Updated the lessons interview at {0}.";
    SkillCurrent => "A entrevista de lições já está em {0}, atualizada.",
        "The lessons interview is already at {0}, up to date.";
    SkillNext => "No seu agente (Claude Code), digite /snowlearner-lessons e diga o que quer aprender.",
        "In your agent (Claude Code), type /snowlearner-lessons and say what you want to learn.";
    SkillNoHome => "Não achei sua pasta pessoal: use --dir <pasta das skills do seu agente>.",
        "Could not find your home folder: use --dir <your agent's skills folder>.";
    // ---------------------------------------------------------------- word card (#464)
    CardWindow => "Snowlearner · Carta", "Snowlearner · Card";
    CardAsk => "Você conhece?", "Know this one?";
    CardHeard => "Você ouviu {0}x", "You heard it {0}x";
    CardForms => "Você ouviu: {0}", "You heard: {0}";
    CardFlip => "Virar", "Flip";
    CardFlipKey => "Espaço", "Space";
    CardHear => "Ouvir", "Hear it";
    CardNoVoice => "Sem voz: snowlearner doctor", "No voice: snowlearner doctor";
    CardKnew => "Eu sabia", "I knew it";
    CardMissed => "Não sabia", "Didn't know";
    CardClose => "Fechar", "Close";
    CardDone => "Cartas de hoje: feitas!", "Today's cards: done!";
    CardTomorrow => "amanhã", "tomorrow";
    CardInDays => "em {0} dias", "in {0} days";
    CardNext => "As próximas voltam {0}. Para derreter a neve, fale: {1} ou clique no orbe.",
        "The next ones return {0}. To melt the snow, speak: {1} or click the orb.";
    CardNoWords => "Nenhuma palavra ouvida ainda", "No word heard yet";
    CardNoWordsHow => "Aperte {0} (ou use o painel, aba ÁUDIO) e toque um vídeo ou podcast em {1}. As palavras viram cartas.",
        "Press {0} (or use the panel, AUDIO tab) and play a video or a podcast in {1}. Its words become cards.";
    CardNoneLeft => "Nenhuma carta por enquanto", "No card for now";
    CardNoneLeftHow => "As palavras ouvidas até agora você já aprendeu nas lições, ou elas não têm significado na lista. Escute mais: {0}.",
        "The words heard so far are ones your lessons taught, or ones with no meaning in the list. Listen to more: {0}.";
    CardAfterLesson => "Primeiro a lição. Abra a carta quando ela terminar.", "Lesson first. Open the card when it ends.";
    // ---------------------------------------------------------------- what's new (#570)
    NewsWindow => "Snowlearner · Novidades", "Snowlearner · What's new";
    NewsHeading => "Novidades", "What's new";
    NewsIn => "Novidades da versão {0}", "What's new in {0}";
    NewsSince => "Novidades desde a versão {0}", "What's new since {0}";
    NewsImprovements => "Melhorias", "Improvements";
    NewsFixes => "Correções", "Fixes";
    NewsMore => "Mais {0} no GitHub, em \"Releases\":", "{0} more on GitHub, in \"Releases\":";
    // ---------------------------------------------------------------- a newer version (#571)
    UpdateWindow => "Snowlearner · Versão nova", "Snowlearner · New version";
    UpdateOut => "Saiu a versão {0}", "Version {0} is out";
    UpdateHave => "Você tem a {0}.", "You have {0}.";
    UpdatePowerShell => "Copie o comando, abra o PowerShell pelo menu Iniciar, cole na janela dele e aperte Enter. Depois abra o Snowlearner de novo.",
        "Copy the command, open PowerShell from the Start menu, paste it in its window and press Enter. Then open Snowlearner again.";
    UpdateTerminal => "Copie o comando, cole em um terminal e aperte Enter. Quando terminar, feche este Snowlearner e abra de novo.",
        "Copy the command, paste it in a terminal and press Enter. When it ends, close this Snowlearner and open it again.";
    UpdatePage => "Esta cópia não veio do instalador. Copie o endereço e abra no navegador para ver a versão nova.",
        "This copy did not come from the installer. Copy the address and open it in the browser to see the new version.";
    UpdateCopy => "Copiar o comando", "Copy the command";
    UpdateCopyAddress => "Copiar endereço", "Copy the address";
    UpdateCopied => "Copiado!", "Copied!";
    UpdateNotCopied => "Não deu para copiar. Veja como atualizar em:", "Could not copy it. See how to update at:";
    UpdateNotNow => "Agora não", "Not now";
    // ---------------------------------------------------------------- updating with one click (#576)
    UpdateNow => "Atualizar", "Update";
    UpdateStarting => "Baixando…", "Downloading…";
    UpdateDownloading => "Baixando {0}%", "Downloading {0}%";
    UpdateRestarting => "Abrindo de novo…", "Opening again…";
    UpdateOneClick => "\"Atualizar\" baixa a versão nova, confere e abre o Snowlearner de novo, com tudo como está.",
        "\"Update\" downloads the new version, checks it and opens Snowlearner again, with everything as it is.";
    UpdateWorking => "O Snowlearner fecha e abre de novo sozinho quando terminar, sem interromper uma lição.",
        "Snowlearner closes and opens again by itself when it is done, without cutting a lesson.";
    UpdateFailedDownload => "A atualização não aconteceu: o download não terminou. Nada mudou.",
        "The update did not happen: the download did not finish. Nothing changed.";
    UpdateFailedDamaged => "A atualização não aconteceu: o arquivo baixado não confere com o SHA-256 publicado. Nada mudou.",
        "The update did not happen: the file downloaded does not match its published SHA-256. Nothing changed.";
    UpdateFailedDisk => "A atualização não aconteceu: não deu para gravar ao lado do programa (disco cheio ou sem permissão). Nada mudou.",
        "The update did not happen: nothing could be written beside the program (full disk or no permission). Nothing changed.";
    UpdateFailedStart => "A atualização não aconteceu: a versão nova não abriu, e a sua voltou.",
        "The update did not happen: the new version did not open, and yours is back.";
    // The end of every GitHub release, in the two languages.
    ReleaseInstall => "Instale com um comando: veja o README. Linux x86_64, macOS (Apple Silicon) e Windows x86_64. O arquivo do macOS entra nesta release assim que o build dele termina.",
        "Install with one command: see the README. Linux x86_64, macOS (Apple Silicon) and Windows x86_64. The macOS file joins this release as soon as its build ends.";
    AlreadyRunning => "O Snowlearner já está aberto: o painel dele foi aberto.",
        "Snowlearner is already open: its panel is now showing.";
    StartFailed => "O Snowlearner não abriu", "Snowlearner did not start";
    PortBlocked => "A porta {0} não está livre: outro programa a usa ou o sistema a reservou (o WSL em modo mirrored reserva uma faixa de portas do Windows). Troque ipc_port em {1} por uma porta livre",
        "Port {0} is not free: another program uses it or the system reserved it (WSL in mirrored mode reserves a range of Windows ports). Change ipc_port in {1} to a free port";
    // ---------------------------------------------------------------- scene
    WarriorCheer => "Vai lá, você consegue!", "Go on, you can do it!";
    MageBlackHole => "Nããão! O buraco negro!", "Nooo! The black hole!";
    WarriorWarm => "Que calor bom! Valeu!", "Nice and warm! Thanks!";
    MageSun => "Aaah! O sol!!", "Aaah! The sun!!";
    WarriorSun => "Que solzão!", "What a sun!";
    MageComet => "Um cometa?! Nããão!", "A comet?! Nooo!";
    WarriorComet => "Que cometa! Olha os foguinhos correndo!", "What a comet! Look at the little flames run!";
    WarriorHello => "Oi! Aperte o atalho e fale comigo!", "Hi! Press the hotkey and talk to me!";
    WarriorFire => "Brrr... vou acender uma fogueira!", "Brrr... I'll light a fire!";
    WarriorCold => "Ai! Que frio!", "Ow! So cold!";
    WarriorIce => "Ai! Gelado!", "Ow! Freezing!";
    WarriorMobs => "Monstros de gelo! Deixa comigo!", "Ice monsters! Leave them to me!";
    WarriorHit => "Toma!", "Take that!";
    WarriorFinish => "Esse foi por você!", "That one's for you!";
    WarriorIcicle => "Ai! Pingente!", "Ow! An icicle!";
    MageFriends => "Venham, amigos do gelo!", "Come, friends of the ice!";
    MageIcicles => "Chuva de gelo!", "Ice rain!";
    MageOwl => "Coruja de gelo, venha!", "Ice owl, come to me!";
    WarriorSlide => "Uhuu! Escorregando!", "Wheee! Sliding!";
    MageSlide => "Aaah! Escorrega!", "Aaah! Slippery!";
    MageSnowboard => "Que pista boa de esqui!", "Nice ski slope you made!";
    MageGoStudy => "Estuda {0}, hein?", "Go study {0}, eh?";
    // ---------------------------------------------------------------- report (CLI, #333)
    ReportDate => "%d/%m/%Y", "%Y-%m-%d";
    ReportTitle => "Resumo de {0} ({1})", "Summary for {0} ({1})";
    ReportNone => "  Nenhuma frase praticada.", "  No phrases practiced.";
    ReportRow => "  {0} {1} = {2}  ({3}/{4} acertos)", "  {0} {1} = {2}  ({3}/{4} right)";
    ReportLearned => "  {0} de {1} frases acertadas", "  {0} of {1} phrases right";
    ReportAnswersTitle => "Respostas de {0} ({1})", "Answers on {0} ({1})";
    ReportNoAnswers => "  Nenhuma resposta neste dia.", "  No answers on this day.";
    ReportTry => "tentativa {0}", "try {0}";
    ReportBox => "caixa {0}", "box {0}";
    ReportBoxMove => "caixa {0} → {1}", "box {0} → {1}";
    ReportWhyMissed => "errada antes", "missed before";
    ReportWhyDue => "revisão", "due";
    ReportWhyNew => "nova", "new";
    ReportWhyExtra => "extra", "extra";
    ReportOnset => "fala em {0} s", "spoke at {0} s";
    ReportGapSeconds => "+{0} s", "+{0} s";
    ReportGapMinutes => "+{0} min", "+{0} min";
    ReportExtraShare => "  Extras: {0}% das perguntas ({1} de {2})", "  Extra: {0}% of questions ({1} of {2})";
    ReportFirstTry => "  Certas de primeira: {0}% ({1} de {2})", "  Right on the first try: {0}% ({1} of {2})";
    ReportRecallShare => "  De memória: {0}% das respostas ({1} de {2})", "  From memory: {0}% of answers ({1} of {2})";
    ReportSlots => "  Novas hoje: {0} de {1} · em aprendizado: {2} de {3}", "  New today: {0} of {1} · learning: {2} of {3}";
}

lines! {
    MageAskRepeat => ["Repita, se for capaz!", "Hah! Diga isso!", "Vamos ver essa pronúncia!"],
        ["Repeat it, if you can!", "Hah! Say that!", "Let's hear that accent!"];
    MageAskRecall => ["Duvido que lembre essa!", "Sem cola agora!", "Essa você já viu. E aí?"],
        ["Bet you don't remember this one!", "No peeking now!", "You've seen this one. Well?"];
    MageLaugh => ["Hahaha! Errou!", "Mais neve pra você!", "Quase... mas não!"],
        ["Hahaha! Wrong!", "More snow for you!", "Close... but no!"];
    MageGroan => ["Argh! Não!", "Impossível!", "Grrr... sorte!"],
        ["Argh! No!", "Impossible!", "Grrr... lucky!"];
    MageGroanWorried => ["Ei... de novo?!", "Para com isso!", "Isso não vai ficar assim!"],
        ["Hey... again?!", "Stop that!", "This won't stand!"];
    MageGroanDesperate => ["Não, não, não! Chega!", "Você não erra nunca?!", "Meu gelo! Meu lindo gelo!"],
        ["No, no, no! Enough!", "Don't you ever miss?!", "My ice! My beautiful ice!"];
    MagePoked => ["Ei! Não me cutuque!", "Mais neve pra você!", "Fale uma frase, se tiver coragem!"],
        ["Hey! Don't poke me!", "More snow for you!", "Say a phrase, if you dare!"];
    MageHeld => [
        "Me solta, aprendiz!",
        "Isso é humilhante!",
        "Eu sou um MAGO, não um brinquedo!",
        "Vou congelar sua tela inteira!",
        "Meu chapéu! Cuidado com o chapéu!",
    ], [
        "Let go of me, apprentice!",
        "This is humiliating!",
        "I am a MAGE, not a toy!",
        "I'll freeze your whole screen!",
        "My hat! Mind the hat!",
    ];
    MageRival => ["Grr, você de novo!", "Isso não acabou!", "Sai da minha neve!"],
        ["Grr, you again!", "This isn't over!", "Get off my snow!"];
    WarriorRival => ["Olha quem apareceu!", "Eu não tenho medo!", "Quer duelar?"],
        ["Look who's here!", "I'm not afraid!", "Want to duel?"];
    // What they say in the truce, by who won the last duel (#600).
    MageRivalWon => ["Ainda dolorido?", "Quer outra aula?", "Gelo 1, espada 0."],
        ["Still sore?", "Want another lesson?", "Ice 1, sword 0."];
    MageRivalLost => ["Não esqueci, viu?", "Foi sorte. Só isso.", "Da próxima vez..."],
        ["I didn't forget.", "That was luck.", "Next time..."];
    WarriorRivalWon => ["Cuidado com o chão.", "Já quer revanche?", "Espada 1, gelo 0."],
        ["Mind the floor, huh.", "Rematch already?", "Sword 1, ice 0."];
    WarriorRivalLost => ["Deixei você ganhar.", "Eu estava aquecendo.", "Escorreguei, tá?"],
        ["I let you win.", "I was warming up.", "I slipped, okay?"];
    MageLanded => ["Hmpf!", "Você vai pagar por isso!", "Ai... minha dignidade."],
        ["Hmph!", "You'll pay for this!", "Ow... my dignity."];
    WarriorHeld => [
        "Ei... isso é constrangedor... 👉👈",
        "Me coloca no chão, por favor...",
        "Todo mundo tá olhando... 👉👈",
        "Eu tenho medo de altura!",
        "N-não precisa me carregar... 👉👈",
        "S-senpai...? 👉👈",
    ], [
        "Hey... this is embarrassing... 👉👈",
        "Put me down, please...",
        "Everybody's looking... 👉👈",
        "I'm scared of heights!",
        "Y-you don't have to carry me... 👉👈",
        "S-senpai...? 👉👈",
    ];
    WarriorLanded => ["Ufa... obrigado? 👉👈", "Chão, doce chão.", "Não conta pra ninguém, tá?", "F-foi até legal... 👉👈"],
        ["Phew... thanks? 👉👈", "Ground, sweet ground.", "Don't tell anyone, ok?", "Th-that was kind of fun... 👉👈"];
    Help => [
        "TECLAS",
        "Espaço: praticar    S: resumo do dia",
        "M: painel           P: pausar o mago",
        "1-4: compromisso    L: trocar idioma",
        "H: esta ajuda       Esc: cancelar",
        "A: ajuda na frase   F: carta de palavra",
        "Orbe: clique = praticar · Ctrl+clique = painel",
        "      Shift+clique = carta de palavra",
        "      botão direito = pausar (buraco negro!)",
        "Clique no mago, no guerreiro, na fogueira...",
    ], [
        "KEYS",
        "Space: practice     S: today's recap",
        "M: panel            P: pause the mage",
        "1-4: commitment     L: switch language",
        "H: this help        Esc: cancel",
        "A: help with the phrase    F: word card",
        "Orb: click = practice · Ctrl+click = panel",
        "      Shift+click = word card",
        "     right click = pause (black hole!)",
        "Click the mage, the warrior, the campfire...",
    ];
}

impl T {
    /// The text with `{0}`, `{1}`… replaced by `args`, in order.
    pub fn fill(self, native: Native, args: &[&dyn std::fmt::Display]) -> String {
        let mut out = self.get(native).to_string();
        for (i, a) in args.iter().enumerate() {
            out = out.replace(&format!("{{{i}}}"), &a.to_string());
        }
        out
    }
}

/// A language's name in the learner's own words ("es" → "espanhol" / "Spanish").
/// Unknown codes (custom decks) stay as written.
/// Why the speech server turned an answer or a key down, in the learner's language.
pub fn refusal(native: Native, why: crate::speech::remote::Refusal) -> &'static str {
    use crate::speech::remote::Refusal;
    match why {
        Refusal::KeyMissing => T::SttKeyMissing,
        Refusal::KeyRefused => T::SttKeyRefused,
        Refusal::Limited => T::SttLimited,
    }
    .get(native)
}

pub fn language_name(native: Native, code: &str) -> String {
    let base = code.split(['-', '_']).next().unwrap_or(code).to_ascii_lowercase();
    let name = match (native, base.as_str()) {
        (Native::PtBr, "en") => "inglês",
        (Native::PtBr, "es") => "espanhol",
        (Native::PtBr, "pt") => "português",
        (Native::PtBr, "fr") => "francês",
        (Native::PtBr, "it") => "italiano",
        (Native::PtBr, "de") => "alemão",
        (Native::PtBr, "nl") => "holandês",
        (Native::En, "en") => "English",
        (Native::En, "es") => "Spanish",
        (Native::En, "pt") => "Portuguese",
        (Native::En, "fr") => "French",
        (Native::En, "it") => "Italian",
        (Native::En, "de") => "German",
        (Native::En, "nl") => "Dutch",
        _ => return code.to_string(),
    };
    name.to_string()
}

/// A Kokoro voice's language letter in the learner's words, with the accent's
/// region where one language has several: `a` → ("American English", "US").
pub fn kokoro_language(native: Native, letter: char) -> Option<(&'static str, Option<&'static str>)> {
    let pt = native == Native::PtBr;
    Some(match letter {
        'a' if pt => ("inglês americano", Some("EUA")),
        'a' => ("American English", Some("US")),
        'b' if pt => ("inglês britânico", Some("RU")),
        'b' => ("British English", Some("UK")),
        'e' => (if pt { "espanhol" } else { "Spanish" }, None),
        'f' => (if pt { "francês" } else { "French" }, None),
        'h' => (if pt { "hindi" } else { "Hindi" }, None),
        'i' => (if pt { "italiano" } else { "Italian" }, None),
        'j' => (if pt { "japonês" } else { "Japanese" }, None),
        'p' => (if pt { "português do Brasil" } else { "Brazilian Portuguese" }, None),
        'z' => (if pt { "chinês mandarim" } else { "Mandarin Chinese" }, None),
        _ => return None,
    })
}

/// Topic keys stay as the decks write them (pt-BR); this is how they read.
pub const TOPICS: &[(&str, &str)] = &[
    ("primeiros contatos", "first contact"),
    ("trabalho", "work"),
    ("tecnologia", "tech"),
    ("entrevista", "job interview"),
    ("cibersegurança", "cybersecurity"),
    ("restaurante", "restaurant"),
    ("viagem", "travel"),
    ("compras", "shopping"),
    ("saúde e social", "health and social"),
    ("comida e compras", "food and groceries"),
    ("rotina e transporte", "routine and transport"),
    ("emergência", "emergency"),
    ("saúde", "health"),
    ("social", "social"),
    ("telefone", "phone"),
    ("casa e burocracia", "home and paperwork"),
    ("gírias e conversa", "slang and small talk"),
    ("negociação e opinião", "negotiation and opinion"),
    ("vida no exterior", "life abroad"),
    ("geral", "general"),
];

/// The practice streak for PROGRESSO: "Sequência: 3 dias", plus "pratique
/// hoje" while today has no right answer yet. None at 0 days.
pub fn streak(native: Native, days: u32, done_today: bool) -> Option<String> {
    let line = match days {
        0 => return None,
        1 => T::StreakOneDay.get(native).to_string(),
        n => T::StreakDays.fill(native, &[&n]),
    };
    Some(if done_today { line } else { T::StreakKeep.fill(native, &[&line]) })
}

/// The streak in the HUD corner: "3 dias". None at 0 days.
pub fn streak_short(native: Native, days: u32) -> Option<String> {
    match days {
        0 => None,
        1 => Some(T::HudStreakOneDay.get(native).to_string()),
        n => Some(T::HudStreakDays.fill(native, &[&n])),
    }
}

/// A topic as the learner reads it; unknown topics (custom decks) as written.
/// A CEFR level as the learner reads it: "pré-A1", "A1"...
pub fn level(native: Native, key: &str) -> String {
    if key == crate::learn::deck::PRE_A1 { T::LevelPreA1.get(native).to_string() } else { key.to_string() }
}

pub fn topic(native: Native, key: &str) -> String {
    match native {
        Native::PtBr => key.to_string(),
        Native::En => TOPICS.iter().find(|(k, _)| *k == key).map_or(key, |(_, en)| en).to_string(),
    }
}

/// The mark before the name of a lesson set the learner made (#651): the
/// same in both languages and in every place their own lessons show.
pub const MINE_MARK: &str = "★";

/// A lesson set's name as every place shows it: "★ Plantão de SRE".
pub fn mine(title: &str) -> String {
    format!("{MINE_MARK} {title}")
}

/// Ticked topics as one short label: "trabalho", "trabalho + viagem",
/// "3 temas", each named by `name` (a set's topic by the set, #651).
/// None when nothing is ticked (= every topic).
pub fn topics_label(native: Native, topics: &[String], name: impl Fn(&str) -> String) -> Option<String> {
    match topics {
        [] => None,
        [one] => Some(name(one)),
        [a, b] => Some(format!("{} + {}", name(a), name(b))),
        many => Some(T::TopicsCount.fill(native, &[&many.len()])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font;

    fn placeholders(s: &str) -> Vec<usize> {
        (0..10).filter(|i| s.contains(&format!("{{{i}}}"))).collect()
    }

    #[test]
    fn every_text_exists_in_both_languages_and_renders_with_the_pixel_font() {
        for t in T::ALL {
            let (pt, en) = (t.get(Native::PtBr), t.get(Native::En));
            assert!(!pt.trim().is_empty() && !en.trim().is_empty(), "{t:?} is empty");
            assert!(font::supports(pt), "{t:?} pt-BR: {pt:?}");
            assert!(font::supports(en), "{t:?} en: {en:?}");
            assert_eq!(placeholders(pt), placeholders(en), "{t:?}: both languages take the same values");
        }
    }

    #[test]
    fn every_line_set_has_lines_in_both_languages_and_renders() {
        for l in Lines::ALL {
            for n in Native::ALL {
                let lines = l.get(n);
                assert!(!lines.is_empty(), "{l:?} {n:?} has no lines");
                for s in lines {
                    assert!(font::supports(s), "{l:?} {n:?}: {s:?}");
                }
            }
        }
    }

    #[test]
    fn english_texts_are_not_left_in_portuguese() {
        // A key copied without translating would read the same in both.
        // "extra" is the same word in both (#333).
        let same_ok = [T::ModeAuto, T::Today, T::PanelTitle, T::RecapDate, T::ReportWhyExtra];
        for t in T::ALL.iter().filter(|t| !same_ok.contains(t)) {
            if t.get(Native::PtBr).chars().filter(|c| c.is_alphabetic()).count() > 3 {
                assert_ne!(t.get(Native::PtBr), t.get(Native::En), "{t:?} is not translated");
            }
        }
    }

    #[test]
    fn fill_puts_values_in_order_and_leaves_the_rest() {
        assert_eq!(T::Attempt.fill(Native::En, &[&2, &3, &"Listen again..."]), "Try 2/3. Listen again...");
        assert_eq!(T::Attempt.fill(Native::PtBr, &[&1, &3, &"x"]), "Tentativa 1/3. x");
        assert_eq!(T::TipPrefix.fill(Native::En, &[&"{1} stays"]), "Tip: {1} stays");
    }

    #[test]
    fn languages_and_topics_read_in_the_learners_words() {
        assert_eq!(language_name(Native::PtBr, "es"), "espanhol");
        assert_eq!(language_name(Native::PtBr, "nl"), "holandês");
        assert_eq!(language_name(Native::En, "nl"), "Dutch");
        assert_eq!(language_name(Native::En, "pt-BR"), "Portuguese");
        assert_eq!(language_name(Native::En, "klingon"), "klingon");
        assert_eq!(topic(Native::En, "trabalho"), "work");
        assert_eq!(topic(Native::PtBr, "trabalho"), "trabalho");
        assert_eq!(topic(Native::En, "meu tema"), "meu tema");
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let en = |k: &str| topic(Native::En, k);
        assert_eq!(topics_label(Native::En, &[], en), None, "nothing ticked = all topics");
        assert_eq!(topics_label(Native::En, &t(&["trabalho"]), en).as_deref(), Some("work"));
        let pt = |k: &str| topic(Native::PtBr, k);
        assert_eq!(topics_label(Native::PtBr, &t(&["trabalho", "viagem"]), pt).as_deref(), Some("trabalho + viagem"));
        assert_eq!(topics_label(Native::En, &t(&["a", "b", "c"]), en).as_deref(), Some("3 topics"));
        for (k, en) in TOPICS {
            assert!(font::supports(k) && font::supports(en), "{k}");
        }
    }

    #[test]
    fn a_set_of_your_own_is_named_with_the_mark_the_font_draws() {
        assert_eq!(mine("Plantão de SRE"), "★ Plantão de SRE");
        assert!(font::supports(&mine("Plantão de SRE")), "the pixel font draws the mark");
        let named = |k: &str| if k == "plantão de sre" { mine("Plantão de SRE") } else { topic(Native::PtBr, k) };
        let t = ["trabalho".to_string(), "plantão de sre".to_string()];
        assert_eq!(topics_label(Native::PtBr, &t[1..], named).as_deref(), Some("★ Plantão de SRE"));
        assert_eq!(topics_label(Native::PtBr, &t, named).as_deref(), Some("trabalho + ★ Plantão de SRE"));
    }
}
