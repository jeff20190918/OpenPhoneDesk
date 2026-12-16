// Portuguese (Brazil) translations of the strings in app.js (keys are the English text).
Object.assign((I18N.pt ||= {}), {
  "Version updates": "Atualizações de versão",
  "App update source has not been configured yet.": "A origem das atualizações do aplicativo ainda não foi configurada.",
  "Check iOS updates": "Verificar atualizações do iOS",
  "Current app version: {version}": "Versão atual do aplicativo: {version}",
  "Battery status unavailable": "Estado da bateria indisponível",
  "Fully charged": "Carga completa",
  "Not charging": "Não está carregando",
  "App version": "Versão do aplicativo",
  // formatting / generic
  "{n} s left": "{n} s restantes",
  "{n} min left": "{n} min restantes",
  "{h} h {m} min left": "{h} h {m} min restantes",
  "Continue": "Continuar",
  "Yes": "Sim",
  "No": "Não",
  "Error": "Erro",
  "Error: {error}": "Erro: {error}",
  "Failed: {error}": "Falhou: {error}",
  "Loading…": "Carregando…",
  "Delete": "Apagar",
  "Deleting…": "Apagando…",
  "Cancel": "Cancelar",
  "Cancelling…": "Cancelando…",
  "Cancelled": "Cancelado",
  "Close": "Fechar",
  "Open": "Abrir",
  "Stop": "Parar",
  "Try again": "Tentar de novo",
  "Start": "Começar",
  "1 item": "1 item",
  "{n} items": "{n} itens",
  "{n} items · {size}": "{n} itens · {size}",
  "{n} selected · {size}": "{n} selecionado(s) · {size}",
  "{n} item(s) deleted.": "{n} item(ns) apagado(s).",
  "{done} of {total}": "{done} de {total}",
  "Total: {done} of {total}": "Total: {done} de {total}",

  // devices
  "Connect the iPhone via USB and tap <b>Trust</b>.": "Conecte o iPhone via USB e toque em <b>Confiar</b>.",
  "Restore": "Restauração",
  "Unknown": "Desconhecido",
  "unknown": "desconhecido",
  "{mode} mode": "Modo {mode}",

  // overview
  "Status": "Status",
  "Connected via USB": "Conectado por USB",
  "Connected via Wi-Fi": "Conectado por Wi-Fi",
  "Name": "Nome",
  "Model": "Modelo",
  "Phone number": "Número de telefone",
  "Carrier": "Operadora",
  "Serial number": "Número de série",
  "Passcode enabled": "Código de acesso ativado",
  "Product type": "Tipo do produto",
  "Model number": "Número do modelo",
  "Board": "Placa",
  "Wi-Fi address": "Endereço Wi-Fi",
  "Modem (baseband)": "Modem (baseband)",
  "Activation": "Ativação",
  "Activated": "Ativado",
  "Time zone": "Fuso horário",
  "Show less": "Mostrar menos",
  "Show all": "Mostrar tudo",
  "⚡ Charging": "⚡ Carregando",
  "unlock the iPhone to see": "desbloqueie o iPhone para ver",
  "{used} used of {total}": "{used} usados de {total}",
  "System": "Sistema",
  "Apps and data": "Apps e dados",
  "Photos and videos on the iPhone": "Fotos e vídeos no iPhone",
  "Other": "Outros",
  "Free": "Livre",
  "Open Apps and Photos to break down \"Other\".": "Abra Apps e Fotos para detalhar \"Outros\".",
  "Couldn't change it: {error}": "Não foi possível alterar: {error}",

  // Recovery / DFU
  "The device is in Recovery mode (iBoot). You can restart it into iOS or switch to DFU mode.":
    "O aparelho está em modo Recovery (iBoot). Você pode reiniciá-lo no iOS ou passar para o modo DFU.",
  "The device is in DFU mode (black screen). DFU can't be exited by software: do a force restart — the app shows how.":
    "O aparelho está em modo DFU (tela preta). Não é possível sair do DFU por software: faça uma reinicialização forçada — o app mostra como.",
  "The device is in the restore environment. Wait for the process to finish without unplugging the cable.":
    "O aparelho está no ambiente de restauração. Aguarde o processo terminar sem desconectar o cabo.",
  "Unknown state.": "Estado desconhecido.",
  "Connect the iPhone with the USB cable.": "Conecte o iPhone pelo cabo USB.",
  "Restarting into Recovery mode…": "Reiniciando em modo Recovery…",
  "Restarting into iOS… this can take up to a minute.": "Reiniciando no iOS… pode levar até um minuto.",
  "the top button": "o botão superior",
  "the side button": "o botão lateral",
  "the volume button nearest the top button": "o botão de volume mais próximo do botão superior",
  "the volume up button": "o botão de aumentar volume",
  "the volume button farthest from the top button": "o botão de volume mais distante do botão superior",
  "the volume down button": "o botão de diminuir volume",
  "Hold the Home button and {side} together until the Apple logo appears": "Segure o botão Início e {side} juntos até aparecer a maçã",
  "Hold {side} and {down} together until the Apple logo appears": "Segure {side} e {down} juntos até aparecer a maçã",
  "Quickly press and release {up}": "Pressione e solte rapidamente {up}",
  "Quickly press and release {down}": "Pressione e solte rapidamente {down}",
  "Hold {side} until the Apple logo appears": "Segure {side} até aparecer a maçã",
  "Hold the Home button and {side} together": "Segure o botão Início e {side} juntos",
  "Release {side} and keep holding the Home button": "Solte {side} e continue segurando o botão Início",
  "Hold {side} and {down} together": "Segure {side} e {down} juntos",
  "Release {side} and keep holding {down}": "Solte {side} e continue segurando {down}",
  "Hold {side} until the screen goes dark": "Segure {side} até a tela apagar",
  "Without letting go, also hold {down}": "Sem soltar, segure também {down}",
  "Enter DFU mode": "Entrar em modo DFU",
  "Exit DFU mode": "Sair do modo DFU",
  "Keep the cable connected. Read the steps, rest your fingers on the buttons and click Start: the app times each step. In DFU the screen stays completely black — if the Apple logo or the Recovery screen appears, you held too long; try again.":
    "Mantenha o cabo conectado. Leia os passos, deixe os dedos nos botões e clique em Começar: o app marca o tempo de cada passo. Em DFU a tela fica totalmente preta — se aparecer a maçã ou a tela de Recovery, você segurou demais; tente de novo.",
  "DFU can't be exited by software. Do a force restart:": "Não é possível sair do DFU por software. Faça uma reinicialização forçada:",
  "Waiting for the device…": "Aguardando o aparelho…",
  "DFU not detected. The timing of each step matters — try again.": "DFU não detectado. O tempo de cada passo importa — tente de novo.",
  "The device is still in DFU. Try again.": "O aparelho ainda está em DFU. Tente de novo.",
  "DFU detected! You can release the buttons.": "DFU detectado! Pode soltar os botões.",
  "Out of DFU — the device is starting up.": "Saiu do DFU — o aparelho está iniciando.",
  "Out of DFU — the device is restarting.": "Saiu do DFU — o aparelho está reiniciando.",

  // photos
  "Reading the iPhone library…": "Lendo a biblioteca do iPhone…",
  "Reading the iPhone library… {n} items": "Lendo a biblioteca do iPhone… {n} itens",
  "Error reading photos: {error}": "Erro ao ler fotos: {error}",
  "Reading albums and media types from the Photos app…": "Lendo álbuns e tipos de mídia do app Fotos…",
  "Albums unavailable: {error}": "Álbuns indisponíveis: {error}",
  "Library": "Biblioteca",
  "All Photos": "Todas as fotos",
  "On the iPhone (downloadable)": "No iPhone (baixáveis)",
  "Favorites": "Favoritos",
  "Hidden": "Ocultos",
  "Recently Deleted": "Apagados recentemente",
  "Media Types": "Tipos de mídia",
  "Standard photos": "Fotos padrão",
  "Videos": "Vídeos",
  "Selfies": "Selfies",
  "Live Photos": "Live Photos",
  "Portrait": "Retrato",
  "Panoramas": "Panoramas",
  "Time-lapse": "Time-lapse",
  "Slo-mo": "Câmera lenta",
  "Cinematic": "Cinematográfico",
  "Bursts": "Sequências",
  "Screenshots": "Capturas de tela",
  "Screen Recordings": "Gravações de tela",
  "Animated": "Animados",
  "Album": "Álbum",
  "Albums": "Álbuns",
  "Reading albums and media types…": "Lendo álbuns e tipos de mídia…",
  "{n} of these items are only in iCloud (Optimize Storage): they show with ☁ and the thumbnail the iPhone keeps, but the original is not on the device and can't be downloaded over the cable.":
    "{n} destes itens estão só no iCloud (Otimizar Armazenamento): aparecem com ☁ e a miniatura que o iPhone guarda, mas o original não está no aparelho e não pode ser baixado por cabo.",
  "{n} items ({size}) · {local} on the iPhone ({localSize})": "{n} itens ({size}) · {local} no iPhone ({localSize})",
  "No items.": "Nenhum item.",
  "Select group": "Selecionar grupo",
  "(only in iCloud)": "(só no iCloud)",
  "Only in iCloud": "Só no iCloud",
  "Ctrl+click or click the circle to select": "Clique com Ctrl ou na bolinha para selecionar",
  "{n} on the iPhone ({size}): the iPhone itself deletes them, as in the Photos app — in our test, without going through Recently Deleted. With iCloud Photos on, they also disappear from iCloud.":
    "{n} no iPhone ({size}): o próprio iPhone apaga, como no app Fotos — no nosso teste, sem passar por Apagados recentemente. Com o Fotos do iCloud ativado, somem também do iCloud.",
  "{n} are Live Photos (the photo and the video go together).": "{n} são Live Photos (a foto e o vídeo vão juntos).",
  "{n} only in iCloud ({size}): they go to Recently Deleted on all devices (recoverable for 30 days).":
    "{n} só no iCloud ({size}): vão para Apagados recentemente em todos os aparelhos (dá para recuperar por 30 dias).",
  "Delete {n} item(s) ({size})?": "Apagar {n} item(ns) ({size})?",
  "Download first whatever you want to keep.": "Baixe antes o que quiser guardar.",
  "Deleting {n} item(s) in iCloud…": "Apagando {n} item(ns) no iCloud…",
  "{n} from iCloud failed ({error})": "{n} do iCloud falharam ({error})",
  "Locating {n} item(s) on the iPhone and deleting… (this can take up to a minute; keep the iPhone unlocked)":
    "Localizando {n} item(ns) no iPhone e apagando… (pode levar até um minuto; mantenha o iPhone desbloqueado)",
  "{n} on the iPhone could not be located with certainty": "{n} do iPhone não foram localizados com certeza",
  "Delete from iPhone": "Apagar do iPhone",
  "Downloading {n} original(s) from iCloud ({size}) to the browser's downloads folder…":
    "Baixando {n} original(is) do iCloud ({size}) para a pasta de downloads do navegador…",
  "Download original from iCloud": "Baixar original do iCloud",
  "Download": "Baixar",
  "No preview on the iPhone.": "Sem pré-visualização no iPhone.",
  "☁ only in iCloud (reduced preview — connect iCloud to see the original)": "☁ só no iCloud (pré-visualização reduzida — conecte o iCloud para ver o original)",
  "Couldn't open the image.": "Não foi possível abrir a imagem.",
  "Live Photo (hover to play)": "Live Photo (passe o mouse)",
  "Preparing the video…": "Preparando o vídeo…",
  "This video can't be played here. Download it to watch.": "Este vídeo não pode ser reproduzido aqui. Baixe-o para assistir.",
  "Converting the video ({codec} {w}×{h}) for playback…": "Convertendo o vídeo ({codec} {w}×{h}) para reproduzir…",
  "Click the video to pause · use the bar to skip": "Clique no vídeo para pausar · use a barra para pular",
  "Couldn't convert this video. Download it to watch.": "Não foi possível converter este vídeo. Baixe-o para assistir.",
  "Downloading {name} from iCloud ({size}) to the downloads folder…": "Baixando {name} do iCloud ({size}) para a pasta de downloads…",
  "Delete {name} from iCloud?": "Apagar {name} do iCloud?",
  "It goes to \"Recently Deleted\" on all your devices (recoverable for 30 days in the Photos app or on icloud.com).":
    "Ele vai para \"Apagados recentemente\" em todos os seus aparelhos (dá para recuperar por 30 dias no app Fotos ou no icloud.com).",
  "Delete from iCloud": "Apagar do iCloud",
  "{name} moved to Recently Deleted.": "{name} foi para Apagados recentemente.",
  "☁ iCloud original": "☁ original do iCloud",
  "Downloading the original from iCloud…": "Baixando o original do iCloud…",
  "Couldn't open the original in iCloud.": "Não foi possível abrir o original no iCloud.",

  // iCloud sign-in
  "☁ Connect iCloud": "☁ Conectar iCloud",
  "Checking iCloud…": "Verificando iCloud…",
  "Hide password": "Esconder senha",
  "Show password": "Mostrar senha",
  "Enter the Apple ID and the password.": "Preencha o Apple ID e a senha.",
  "Connecting to Apple…": "Conectando à Apple…",
  "Password accepted.": "Senha aceita.",
  "iCloud connected.": "iCloud conectado.",
  "Enter the 6-digit code.": "Digite os 6 dígitos do código.",
  "Verifying the code…": "Verificando o código…",

  // transfer tray
  "Downloading {i}/{n}": "Baixando {i}/{n}",
  "{n} items downloaded": "{n} itens baixados",
  "Cancelled · {i}/{n} downloaded": "Cancelado · {i}/{n} baixados",
  "{n} failed": "{n} falharam",
  "Verifying IPSW…": "Verificando IPSW…",
  "Downloading IPSW": "Baixando IPSW",
  "IPSW downloaded": "IPSW baixado",
  "Download error": "Erro no download",
  "Open folder": "Abrir pasta",

  // apps
  "Reading installed apps…": "Lendo os apps instalados…",
  "Error reading the apps: {error}": "Erro ao ler os apps: {error}",
  "Calculating the size of each app (takes about 1 minute)…": "Calculando o tamanho de cada app (leva cerca de 1 minuto)…",
  "Couldn't calculate the sizes.": "Não foi possível calcular os tamanhos.",
  "{n} apps": "{n} apps",
  "Files": "Arquivos",
  "Remove": "Remover",
  "Deletes the app and {size} of data, like deleting it on the Home Screen. This can't be undone (unless the data is in a backup or in the app's cloud).":
    "Apaga o app e {size} de dados, como apagar na tela de início. Não pode ser desfeito (a não ser que os dados estejam num backup ou na nuvem do app).",
  "Deletes the app and all its data, like deleting it on the Home Screen. This can't be undone (unless the data is in a backup or in the app's cloud).":
    "Apaga o app e todos os dados dele, como apagar na tela de início. Não pode ser desfeito (a não ser que os dados estejam num backup ou na nuvem do app).",
  "Remove \"{name}\" from the iPhone?": "Remover \"{name}\" do iPhone?",
  "Remove app": "Remover app",
  "Removing…": "Removendo…",
  "{name} removed.": "{name} removido.",

  // files
  "Images": "Imagens",
  "Audio": "Áudio",
  "Documents": "Documentos",
  "Archives": "Compactados",
  "Databases": "Bancos de dados",
  "Folders": "Pastas",
  "Folder": "Pasta",
  "iPhone (media: DCIM, Downloads, Books…)": "iPhone (mídia: DCIM, Downloads, Books…)",
  "App: {name}": "App: {name}",
  "Reading the folder…": "Lendo a pasta…",
  "Searching for files… {n} files in {dirs} folders": "Procurando arquivos… {n} arquivos em {dirs} pastas",
  "Search stopped: showing what was found so far.": "Busca interrompida: mostrando o que foi encontrado até agora.",
  "Show more ({n} left)": "Mostrar mais ({n} restantes)",
  "Nothing matches the filter.": "Nada corresponde ao filtro.",
  "Empty folder.": "Pasta vazia.",
  "(folder and everything in it)": "(pasta e tudo dentro dela)",
  "Delete {n} item(s) from the iPhone ({size})?": "Apagar {n} item(ns) do iPhone ({size})?",
  "This can't be undone.": "Isso não pode ser desfeito.",
  "{n} item(s) couldn't be deleted.": "{n} item(ns) não puderam ser apagados.",
  "New folder name:": "Nome da nova pasta:",
  "Uploading {i}/{n}: {name} ({size})…": "Enviando {i}/{n}: {name} ({size})…",
  "{n} file(s) uploaded.": "{n} arquivo(s) enviado(s).",

  // screen
  "Checking the iPhone…": "Verificando o iPhone…",
  "Connect the iPhone with the USB cable to see the screen.": "Conecte o iPhone pelo cabo USB para ver a tela.",
  "Turn on <b>Developer Mode</b> on the iPhone: Settings › Privacy & Security › Developer Mode. The iPhone restarts and asks for confirmation. Then come back here.":
    "Ative o <b>Modo de Desenvolvedor</b> no iPhone: Ajustes › Privacidade e Segurança › Modo de Desenvolvedor. O iPhone reinicia e pede confirmação. Depois volte aqui.",
  "Couldn't open the connection to the iPhone: {error}": "Não foi possível abrir a conexão com o iPhone: {error}",
  "To see the screen, the app needs to mount Apple's <b>developer image</b> on the iPhone (a download of about 17 MB, personalized by Apple for this device). It changes nothing on the iPhone and is removed by itself when it restarts.":
    "Para ver a tela, o app precisa montar a <b>imagem de desenvolvedor</b> da Apple no iPhone (download de cerca de 17 MB, personalizada pela Apple para este aparelho). Ela não altera nada no iPhone e é removida sozinha quando ele reinicia.",
  "Starting mirroring (a few seconds)…": "Iniciando o espelhamento (alguns segundos)…",
  "{n} fps": "{n} quadros/s",
  "reconnecting…": "reconectando…",
  "no connection": "sem conexão",
  "Downloading and mounting the developer image… (this can take 1 to 2 minutes)": "Baixando e montando a imagem de desenvolvedor… (pode levar 1 a 2 minutos)",
  "Mirroring stopped.": "Espelhamento encerrado.",
  "View again": "Ver de novo",
  "Characters not sent (the iPhone keyboard is US English): {chars}": "Caracteres não enviados (o teclado do iPhone é americano): {chars}",

  // update
  "No signed versions found.": "Nenhuma versão assinada encontrada.",
  "signed": "assinado",
  "current version": "versão atual",
  "older (would require a restore)": "mais antiga (exigiria restauração)",
  "Reinstall": "Reinstalar",
  "Update": "Atualizar",
  "Download IPSW": "Baixar IPSW",
  "Verifying…": "Verificando…",
  "compatible": "compatível",
  "not compatible with this device": "não compatível com este aparelho",
  "signed by Apple": "assinado pela Apple",
  "signature not checked": "assinatura não verificada",
  "not signed": "não assinado",
  "update": "atualização",
  "older than the current one": "mais antiga que a atual",
  "Connect the iPhone with the USB cable to update.": "Conecte o iPhone pelo cabo USB para atualizar.",
  "Checking the IPSW and the iPhone…": "Verificando o IPSW e o iPhone…",
  "Couldn't check: {error}": "Não foi possível verificar: {error}",
  "Stop the update?": "Interromper a atualização?",
  "Stopping can leave the iPhone in recovery mode.": "Interromper pode deixar o iPhone em modo de recuperação.",
  "Stop update": "Interromper",
  "Preparing…": "Preparando…",
  "Update complete! The iPhone will finish setting up and restart.": "Atualização concluída! O iPhone vai terminar de configurar e reiniciar.",
  "The update failed (code {code}). See the log below.": "A atualização falhou (código {code}). Veja o log abaixo.",
  "Sending to the iPhone": "Enviando para o iPhone",
  "Copying the new iOS to the iPhone": "Copiando o novo iOS para o iPhone",
  "Verifying the copied system": "Verificando o sistema copiado",
  "Writing firmware": "Gravando firmware",
  "Updating the modem": "Atualizando o modem",
  "Sending component firmware": "Enviando firmwares dos componentes",
  "Preparing the system volume": "Preparando o volume do sistema",
  "Preparing storage": "Preparando o armazenamento",
  "Mounting volumes": "Montando volumes",
  "Unmounting volumes": "Desmontando volumes",
  "Checking volumes": "Verificando volumes",
  "Checking": "Verificando",
  "Sending {what} to the iPhone": "Enviando {what} para o iPhone",
  "Updating component ({name})": "Atualizando componente ({name})",
  // backups
  " (a backup of another iPhone: {name})":
    " (um backup de outro iPhone: {name})",
  "Back up":
    "Fazer backup",
  "Back up now":
    "Fazer backup agora",
  "Backed up {date}":
    "Backup em {date}",
  "Backing up the iPhone · {pct}":
    "Fazendo backup do iPhone · {pct}",
  "Backup complete.":
    "Backup concluído.",
  "Backup encryption turned off.":
    "Criptografia dos backups desligada.",
  "Backup encryption turned on.":
    "Criptografia dos backups ligada.",
  "Backup password":
    "Senha do backup",
  "Calendar":
    "Calendário",
  "Call history":
    "Histórico de chamadas",
  "Choose a password for this iPhone's backups. Keep it safe: without it, encrypted backups can't be restored. The iPhone may ask for its passcode.":
    "Escolha uma senha para os backups deste iPhone. Guarde-a bem: sem ela, backups criptografados não podem ser restaurados. O iPhone pode pedir o código dele.",
  "Connecting…":
    "Conectando…",
  "Contacts":
    "Contatos",
  "Couldn't read the backups: {error}":
    "Não foi possível ler os backups: {error}",
  "Delete this backup?":
    "Apagar este backup?",
  "Done. The iPhone is restarting to finish.":
    "Pronto. O iPhone está reiniciando para terminar.",
  "Encrypt backups":
    "Criptografar backups",
  "Enter the current backup password. The iPhone may ask for its passcode.":
    "Digite a senha atual dos backups. O iPhone pode pedir o código dele.",
  "Entire iPhone":
    "iPhone inteiro",
  "Everything on {device} is replaced by the backup of {date}, iOS {ios}{other}. Anything newer on the iPhone is lost. Turn off Find My first and keep the cable connected; the iPhone restarts at the end.":
    "Tudo no {device} é substituído pelo backup de {date}, iOS {ios}{other}. O que for mais novo no iPhone se perde. Desligue o Buscar antes e mantenha o cabo conectado; o iPhone reinicia no final.",
  "Keep the iPhone connected and unlocked until the backup finishes.":
    "Mantenha o iPhone conectado e desbloqueado até o backup terminar.",
  "Keep the iPhone connected and unlocked. The first backup can take a long time; the next ones only copy what changed.":
    "Mantenha o iPhone conectado e desbloqueado. O primeiro backup pode demorar bastante; os próximos só copiam o que mudou.",
  "Last backup: {date} · iOS {ios} · {size}":
    "Último backup: {date} · iOS {ios} · {size}",
  "Messages":
    "Mensagens",
  "No backups yet.":
    "Nenhum backup ainda.",
  "Not backed up yet":
    "Sem backup ainda",
  "Notes":
    "Notas",
  "Only in encrypted backups":
    "Só em backups criptografados",
  "Preparing the restore…":
    "Preparando a restauração…",
  "Reading backups…":
    "Lendo os backups…",
  "Restore the entire iPhone?":
    "Restaurar o iPhone inteiro?",
  "Restore {what} from {date}?":
    "Restaurar {what} de {date}?",
  "Restore…":
    "Restaurar…",
  "Restoring · {pct} · don't disconnect the iPhone":
    "Restaurando · {pct} · não desconecte o iPhone",
  "Safari bookmarks":
    "Favoritos do Safari",
  "Saved in {path}":
    "Salvos em {path}",
  "Saves this app's data (documents, settings, chats…) to restore it later":
    "Salva os dados deste app (documentos, ajustes, conversas…) para restaurar depois",
  "Saving the selected data…":
    "Salvando os dados escolhidos…",
  "This iPhone encrypts its backups. Enter the backup password (the one chosen when encryption was turned on, not the iPhone's passcode).":
    "Este iPhone criptografa os backups. Digite a senha do backup (a escolhida ao ligar a criptografia, não o código do iPhone).",
  "This iPhone hasn't been backed up by this app yet.":
    "Este app ainda não fez backup deste iPhone.",
  "Turn off":
    "Desligar",
  "Turn off encryption":
    "Desligar a criptografia",
  "Turn on":
    "Ligar",
  "Update backup":
    "Atualizar backup",
  "didn't finish":
    "não terminou",
  "encrypted":
    "criptografado",
  "{n} files":
    "{n} arquivos",
  "{size} free":
    "{size} livres",
  "{what} from {date} ({size}) is deleted from this computer. The iPhone isn't touched.":
    "{what} de {date} ({size}) é apagado deste computador. O iPhone não é alterado.",
  "{what} goes back to how it was on {date}; what changed in it since then is lost. Everything else stays as it is now: the iPhone is backed up first, then restored with only this part replaced. Turn off Find My first and keep the cable connected; the iPhone restarts at the end.":
    "{what} volta a ficar como estava em {date}; o que mudou nele desde então se perde. Todo o resto fica como está agora: primeiro é feito um backup do iPhone, depois ele é restaurado trocando só essa parte. Desligue o Buscar antes e mantenha o cabo conectado; o iPhone reinicia no final.",
  // macOS
  "⌘-click or click the circle to select":
    "Clique com ⌘ ou na bolinha para selecionar",
});
