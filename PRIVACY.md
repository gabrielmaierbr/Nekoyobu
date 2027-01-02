# Política de privacidade

Vale desde 23 de dezembro de 2026, para a versão 0.10.0 ou mais nova do Nekoyobu. Última mudança: janeiro de 2027. Foi escrita seguindo a Lei Geral de Proteção de Dados (LGPD, Lei 13.709/2018).

**Em poucas palavras:** não há conta, propaganda nem coleta de uso. A chamada vai direto entre os computadores, cifrada. O que fica salvo fica no seu computador e no de quem conversou com você, por 6 meses.

## Quem é o responsável

O autor do projeto, [@gabrielmaierbr](https://github.com/gabrielmaierbr), pessoa física, sem fins comerciais. O contato é a [página do projeto](https://github.com/gabrielmaierbr/Nekoyobu/issues). Ela é pública: não escreva dados pessoais nela. Se precisar tratar de algo reservado, diga só isso, e combinamos outro meio.

## O que passa pelos servidores do projeto

Dois servidores, um principal e um de reserva, apresentam quem tem o convite a quem abriu a sala, e os amigos uns aos outros. Eles não recebem voz, tela, câmera, mensagens nem arquivos.

| | |
|---|---|
| **O que veem** | O IP de quem se conecta, um número de sala que não revela o convite, os horários e o tamanho das mensagens de entrada. Com a lista de amigos ligada, também um número fixo, calculado do seu ID, enquanto o programa está aberto. O mesmo vale para o código de um servidor que você hospeda ou visita |
| **O que não veem** | A senha do convite, apelidos, IDs, quem é amigo de quem e o conteúdo dos pedidos, que chegam cifrados |
| **Para quê** | Ligar as pessoas que pediram para entrar na mesma sala, ou que são amigas, e barrar excesso de conexões |
| **Base legal** | Execução do serviço pedido por você (LGPD, art. 7º, V) e segurança (art. 7º, IX) |
| **O que fica salvo neles** | Só uma marca de quem abriu a sala ou atende pelo ID, sem nome nem IP, apagada cerca de dez minutos depois. **Um pedido de amizade** para quem está com o programa fechado espera ali, cifrado, até a pessoa abrir o programa, até quem pediu desistir ou por um mês. Junto do pedido fica uma marca curta da rede de onde ele veio, que não permite voltar ao IP e só serve para uma rede não encher a fila de alguém. Não há registro de visitas. **Se você vinculou mais de um computador**, a sua lista de amigos, a de servidores (desde a 0.34.0), a de salas e a de quem você bloqueou, silenciou ou conferiu, com o volume de cada um (desde a 0.35.0), também esperam ali por até um mês, cifradas com a chave da sua conta: só os seus dispositivos as abrem. Desde a 0.37.2, **as mensagens particulares que um dos seus dispositivos ainda não recebeu** também esperam ali, com os nomes dos arquivos enviados e sem o conteúdo deles. Vão cifradas com uma chave que só os dispositivos da lista da sua conta têm: nem o autor as lê, nem um que você desvinculou abre as novas. Elas saem dali depois que todos receberam, na próxima vez que o dispositivo que as deixou abrir ou mandar algo, ou em um ano. Com um dispositivo só, nada disso acontece. **Ao vincular um dispositivo pelo QR**, uma cópia do perfil passa por ali, cifrada com o código do QR. Ela some quando o outro dispositivo a lê, quando você fecha o quadro ou em 10 minutos. Se o programa fechar antes disso, some na próxima vez que ele abrir. **Se você ativou a recuperação do perfil**, uma cópia dele fica ali, cifrada: o segredo da conta, o nome, a foto, os amigos, os bloqueios, as salas e os servidores, sem as conversas. Só o seu código de recuperação a encontra e a abre, e ele nunca passa por ali: nem o autor consegue ler a cópia, nem saber de quem é. Ela some quando você a desativa, ou depois de um ano sem o programa a renovar. Para ninguém encher o espaço de todos, o servidor conta por um dia quantas cópias novas vieram de cada rede, também por uma marca, e não pelo IP. |

**O seu lugar neles:** desde a 0.38.1, eles lembram por até 400 dias, depois da última vez que você abriu o programa, que o número calculado do seu ID é seu, por uma prova que não diz quem você é. Assim ninguém fica no seu lugar com você fora. Se alguém chegar lá antes, o programa mostra a sua chave pública, e só nessa hora o servidor consegue saber o seu ID.

**A idade da conta:** desde a 0.38.1, o programa pede uma vez que um dos servidores assine desde quando a sua conta existe. Ele recebe só um resumo da chave, não o guarda, e conta por um dia quantas contas novas pediram isso em cada rede, por uma marca, e não pelo IP. A certidão vai aos servidores de grupo em que você entra, que podem pedir aprovação de contas novas.

Os servidores também **carimbam a hora** do registro das conversas. O seu computador manda só um resumo (SHA-256), que não revela o conteúdo, e recebe a hora assinada. Nada disso fica salvo neles.

Com a lista de amigos ligada, o programa aberto também deixa uma ligação no servidor principal, só para **contar quantas pessoas estão online**. Ela não leva nome, ID nem nada que diga de quem é, e só o último total fica salvo. Quem desliga a lista de amigos não é contado e não vê o número.

## Outros serviços

- **Cloudflare:** hospeda os dois servidores e responde ao seu computador qual é o seu IP público, para a ligação direta funcionar.
- **GitHub:** o programa procura versões novas ao abrir e a cada seis horas. Dá para desligar em Preferências, Atualizações.
- **Sites dos links que você manda:** o seu computador abre a página para montar a prévia, como se você a visitasse. Quem recebe não se conecta ao site. Dá para desligar em Preferências, Conexão.

Todos veem o seu IP, e podem tratá-lo fora do Brasil, conforme as políticas deles.

## Denúncias e banimentos

Desde a 0.38.0, denunciar alguém manda à **equipe do Nekoyobu** as mensagens que você marcou, o motivo que escreveu e o que foi dito até uma hora antes e depois, com o nome, o ID e a hora de cada pessoa. **As mensagens dos outros nesse intervalo vão junto**, para a equipe entender o caso sem ninguém esconder uma parte. Não vão imagens, arquivos nem IPs. Em um servidor de grupo, quem junta tudo é o servidor, e a administração dele também lê.

- **Quem lê:** só a equipe, escolhida pelo autor. A denúncia vai cifrada, e os servidores do projeto não a abrem. Quem foi denunciado não fica sabendo quem denunciou por aqui.
- **Quem denuncia:** a equipe vê o ID de quem mandou.
- **Por quanto tempo:** a denúncia fica até um ano nos servidores do projeto, cifrada. Em um servidor de grupo, até um mês depois de a administração a encerrar, ou por 180 dias.
- **O registro da equipe** guarda quem denunciou, quem foi banido, o nome, o prazo, o motivo, o recurso e quem decidiu, cifrado, nos servidores do projeto e nos computadores da equipe. Serve para conferir uma decisão e julgar um recurso.
- **A lista de banidos** passa de programa a programa e fica nos servidores de grupo e nos do projeto: um resumo do ID, o prazo e o motivo, sem nome e sem quem baniu. Quem já conhece o ID de alguém consegue conferir se essa pessoa está nela. Um banimento que acabou sai dos programas 180 dias depois.
- **Base legal:** proteger quem usa o programa (LGPD, art. 7º, IX) e o exercício de direitos (art. 7º, VI).

## Quem está na sua chamada

Voz, tela, câmera, mensagens e arquivos vão direto entre os computadores, cifrados. Para isso, **as pessoas da sala recebem o IP umas das outras**, além do nome, da foto, do banner, do efeito em volta da foto e do ID. Quando quem cria a sala tem um servidor de grupo na internet, ela passa por ele, já cifrada, e só recebe o seu IP quem você marcou como de confiança, se a pessoa também marcou você. Entre apenas em salas de gente em quem você confia. Nas salas que você abre, quem você não conhece espera a sua resposta antes de entrar. Dá para desligar em Preferências, Privacidade.

No computador de cada participante ficam salvos, por **6 meses**:

- as mensagens do chat, quem as escreveu e a hora;
- quem entrou e saiu, com apelido, código do computador, IP e porta;
- o nome, o tamanho e o resumo (SHA-256) dos arquivos enviados, nunca o conteúdo.

O que se desenha por cima de uma tela e o vídeo de **Assistir junto** não ficam salvos. O arquivo do vídeo vai direto de quem o escolheu a quem pedir para ver.

Mensagens particulares ficam só nos dispositivos das duas pessoas da conversa. **Para quê:** para quem sofrer uma ameaça ou um crime ter como provar (LGPD, art. 7º, VI). O autor do projeto não tem acesso, a não ser ao que alguém mandar em uma denúncia. O que cada pessoa faz com a cópia dela é responsabilidade dela.

Cada mensagem leva uma assinatura feita com a chave do seu computador. Ela permite conferir depois que a mensagem saiu dali e não foi alterada.

## Servidores de grupo

Um grupo pode ter um servidor próprio, que guarda o chat, os arquivos, a foto, o banner e o efeito de cada membro, e as imagens do servidor e dos canais. **Quem o hospeda não é o autor do programa**, e é quem responde pelos dados que estão lá.

- Quem hospeda pode ler os canais e os arquivos, e vê o seu IP, o seu ID, o seu nome e quando você está com o programa aberto.
- Nos canais de voz, quem hospeda e os membros veem quem está em cada um. Em um servidor na internet, como uma VPS, voz, tela e câmera passam por ele, já cifradas, para um membro não ver o IP do outro, e nada disso fica salvo nele. **Duas pessoas que marcaram uma à outra como de confiança** se ligam direto, e uma pode ver o IP da outra, como na lista de amigos. Os dois lados precisam ter escolhido.
- **Ao transmitir a tela em um canal de voz**, uma imagem parada e pequena dela vai ao servidor de tempos em tempos, para quem pode entrar no canal a ver antes. Ela não fica salva e some quando a transmissão acaba, mas quem hospeda poderia vê-la. Dá para desligar em **Prévia no servidor**, na tela de compartilhar.
- **Punições:** o servidor guarda o tipo, o prazo e o motivo que a administração escreveu, e quem as deu. A pessoa punida lê tudo isso. Guarda também quem aceitou as regras.
- **Em um servidor na casa de alguém**, voz, tela e câmera vão direto entre os computadores de quem está no canal, e **os membros podem ver o IP uns dos outros**. O mesmo vale se quem hospeda desligar o repasse. Um programa anterior à versão 0.21.0 continua passando pelo servidor.
- A conversa escrita de cada canal de voz fica salva no servidor, como a dos outros canais. A administração pode silenciar alguém, e o servidor lembra disso até ser desfeito.
- **O que você já leu:** desde a 0.34.0, o servidor guarda a última mensagem que você leu em cada canal, para os seus dispositivos mostrarem o mesmo. O programa não mostra isso a outros membros. Quem hospeda pode ver nos dados do servidor. Sai quando você deixa o servidor.
- **Quantas pessoas novas chegam de cada rede:** desde a 0.37.2, a administração de um servidor em uma máquina na internet pode limitar isso por dia. Para contar, ele faz uma marca do seu endereço com um segredo sorteado ao abrir. A marca fica só na memória, por até um dia, e some quando o servidor fecha.
- **Lembretes da administração e salas de voz dos membros:** desde a 0.37.2, o servidor guarda os lembretes que a administração escreve para si, com o nome de quem escreveu, até alguém os apagar. Os programas só os mostram à administração, mas quem hospeda pode ler. De uma sala aberta por um membro, ele guarda de quem ela é e a última atividade, até ela fechar.
- **Megafone:** desde a 0.35.0, o servidor guarda o aviso que a administração publicou, com o nome de quem publicou, até alguém o tirar ou o tempo dele acabar, e qual foi o último que você dispensou. O programa não mostra a outros membros o que você dispensou.
- O que você escreve leva a sua assinatura, e o programa de quem lê a confere: quem hospeda não consegue trocar as suas palavras.
- Ao editar uma mensagem, as versões anteriores continuam no servidor, e quem vê o canal pode lê-las. Apagar a mensagem apaga todas.
- A prévia de um link é feita pelo seu computador, que abre a página, e fica salva no servidor com a mensagem. Quem lê não se conecta ao site. Dá para desligar nas Preferências. Desde a 0.38.1, em um servidor em uma máquina na internet, quem abre a página é o servidor, para ninguém inventar o título: o site vê o IP dele, e não o seu. A administração pode mudar isso.
- Desde a 0.38.1, o servidor guarda quem enviou cada arquivo, para a conta do espaço de cada pessoa.
- **Uma mensagem particular a quem está com o programa fechado** espera por essa pessoa em um servidor em que os dois estão, cifrada de um jeito que só ela abre. Vale para amigos e, desde a 0.32.0, para qualquer membro do servidor: para isso, ele guarda uma chave pública de cada um. De quem você bloqueou, ou cujo pedido recusou, nada chega. Quem hospeda vê de quem é, para quem e quando, e não o que ela diz. O conteúdo some do servidor quando a pessoa a recebe, ou em 180 dias.
- Dois amigos no mesmo servidor também se acham por ele: o pedido de ligação passa cifrado, e nada disso fica salvo.
- Ao sair, você escolhe entre deixar o que escreveu ou apagar tudo daquele servidor. Cópias de segurança de quem hospeda podem continuar existindo.
- O servidor anota por 180 dias o que a administração faz e quem entra ou sai dele: nome, ID, ação e hora. Só a administração lê. O texto de uma mensagem apagada não fica.
- Se você ligar a verificação em duas etapas, o servidor guarda o segredo que gera os códigos e um resumo que reconhece os seus computadores.
- Uma sala que passa pelo servidor de quem a criou não deixa nele mensagens, nomes nem IDs: só a senha dela e a data em que foi aberta, por até 90 dias. Quem hospeda vê o IP de quem está na sala.
- O autor do programa não tem acesso a esses servidores.
- **Um servidor pode ficar no computador de um membro**, dentro do próprio programa. Os outros entram por um código, e a ligação vai direto entre os dois computadores. Quem hospeda e quem entra veem o IP um do outro. Quem ainda não foi aceito não recebe o IP de quem hospeda.
- **Conteúdo +18:** a administração pode marcar um servidor ou um canal. Você confirma a sua idade uma vez, e isso fica salvo só no seu computador: ninguém recebe a resposta.
- **A rádio de um servidor** toca por um robô que é do próprio servidor. Quem hospeda sabe quem a ligou e o que toca, e nada do som fica salvo.
- **Se você hospeda**, tudo fica na pasta que você escolher. Sem escolha, é uma com o nome do servidor, dentro de `Servers`, na sua pasta de usuário. Ela continua lá se você parar. Os arquivos e as mensagens não são cifrados no disco. Para apagar, pare de hospedar e apague a pasta.

## Amigos

Cada pessoa tem um **ID permanente**, que sai da chave do computador dela. Com a lista de amigos ligada:

- **Os seus amigos** veem o seu status (online, ausente ou ocupado, e se você está só pelo celular), o jogo aberto e há quanto tempo você joga. O status **Ausente** entra sozinho depois de 10 minutos sem ninguém mexer no computador. Dá para não mostrar o jogo em Preferências, Transmissão.
- **A frase do perfil**, se você escrever uma, aparece para os amigos, para quem está em uma sala com você e para os membros dos seus servidores.
- **Insígnias** são dadas pelo autor do projeto. As dos **primeiros 50, 100 e 500** vão a quem entrar, uma por pessoa e na ordem de chegada, enquanto houver: com a lista de amigos ligada, o programa manda o seu ID ao autor, uma vez por dia, até a insígnia chegar e no máximo 10 vezes. O pedido vai lacrado pelos pontos de encontro, só o computador do autor o abre, e nele vai só o ID, sem nome nem IP. O autor guarda os IDs de quem recebeu, para poder tirar a insígnia se a pessoa pedir. As outras, ele dá a quem escolhe. Os programas contam uns aos outros quais existem, só com um resumo do ID de cada pessoa: quem já conhece alguém vê a insígnia dela, e o resumo não revela o ID a mais ninguém. Quem não quiser a sua pode pedir para tirar.
- **Invisível:** você aparece como offline para os amigos e nos servidores, e continua recebendo mensagens. O programa dos seus amigos sabe que você está ligado, e só não mostra. Quem hospeda um servidor em que você está também pode saber.
- **Os seus amigos** veem quando você está com o programa aberto. **Com a confiança dos dois lados,** os computadores de vocês ficam ligados direto, e cada um pode ver o IP do outro mesmo fora de uma sala. Sem ela, a conversa e a chamada passam, já cifradas, por um servidor de grupo na internet em que vocês dois estejam, e quem o hospeda vê o IP dos dois. Sem um servidor assim, só há conversa com a confiança dos dois. Vale desde a 0.37.1: quem já era seu amigo antes dela continua marcado como de confiança, e você pode desmarcar.
- **Um amigo** pode chamar você para conversar. Se você estiver com outro programa na frente, o aviso aparece por cima dele. Quem chama sabe se você recusou.
- **Quem só tem o seu ID** pode mandar um pedido, e consegue descobrir se o programa está aberto. Não vê o seu IP nem o seu nome.
- As mensagens vão cifradas de um computador ao outro e ficam no registro dos dois, por 6 meses. Quem usa a conta em mais de um dispositivo as tem em todos: entre os seus, elas vão direto ou, com algum desligado, esperam cifradas nos servidores do projeto. O programa as mostra de novo ao abrir: quem usar o seu computador com ele aberto pode lê-las.
- **Quem perde o código de recuperação** pode pedir outro, que passa a valer em 7 dias. O pedido vai aos seus amigos e aos seus servidores, só com a hora e as chaves públicas da conta, para eles avisarem os seus outros computadores. Qualquer um deles pode cancelar.

Dá para remover um amigo a qualquer hora, e desligar a lista em Preferências, Privacidade. Desligada, ninguém encontra você pelo ID.

## O que fica no seu computador

Tudo fica na sua pasta de usuário: `%APPDATA%\Nekoyobu` no Windows, `~/.local/share/Nekoyobu` no Linux, e `~/Library/Application Support/Nekoyobu` no Mac. Quem usa o programa desde antes da 0.21.0 tem a pasta com o nome de então, e ela passa a este na primeira vez que a 0.33.0 abrir. Até a versão 0.12.3 ficava em `Data`, ao lado do programa, e ele leva de lá na primeira vez. Com um arquivo `portatil.txt` ao lado do programa, continua ali.

- **Perfis:** cada um tem os próprios dados. Com um PIN, a identidade, as conversas e os servidores dele também ficam cifrados com o PIN.
- **Um perfil novo por dia:** desde a 0.37.2, o programa guarda no seu dispositivo a hora em que o último perfil nasceu, e mais nada. Ela não é enviada a ninguém e fica depois de excluir o perfil.
- **Jogo aberto:** o programa olha quais janelas estão abertas para mostrar o nome e o ícone do jogo a você e aos seus amigos, com o tempo de jogo. Vai direto ao computador deles, e não é salvo. Dá para desligar os dois nas Preferências.
- **O que toca no Spotify ou no YT Music:** o programa pergunta ao sistema (no Mac, o próprio Spotify avisa) o que o Spotify ou o ytm-rs, um programa para o YT Music, estão tocando neste computador (título, artista, álbum, capa e em que ponto está) para mostrar a você e aos seus amigos. Só esses dois, e só enquanto tocam: outros programas não são olhados, e nada é pedido à internet nem à sua conta. Vai direto ao computador dos amigos, e não é salvo. Dá para desligar nas Preferências.
- **A rádio,** no Windows: só existe quando alguém escreve `!radio` em uma chamada. O computador dessa pessoa procura e toca as músicas no YouTube Music, sem conta nenhuma, com o [Aeri](https://github.com/grapedjuice/aeri), um programa livre de outras pessoas que vem junto. O Google recebe o IP dela e o que os participantes pediram. O [Better Lyrics](https://betterlyrics.org), de onde vem a letra, recebe o IP dela e o nome, o artista, o álbum e a duração de cada música. O Aeri também pode consultar serviços de letras e o SponsorBlock, como diz a [política dele](https://github.com/grapedjuice/aeri/blob/main/PRIVACY.md). Quem só ouve recebe o som, a capa e a letra pelo servidor do grupo ou, em uma sala, direto do computador de quem ligou a rádio, e não se conecta a esses sites. O Nekoyobu não é ligado ao projeto Aeri.
- **Avisos do sistema:** com o programa em segundo plano, uma mensagem particular ou uma menção aparece nas notificações do seu sistema, com o nome, a foto e o começo do texto. O sistema pode guardá-las no histórico dele. Dá para desligar em Preferências, Sons.
- **Preferências:** nome, status, frase do perfil, foto, banner, efeito, idioma, tema, cores, fonte, aparelhos de som, qualidade e o tamanho da janela.
- **Imagens dos servidores e dos canais, e as fotos de perfil de quem está neles e dos seus amigos,** para abrirem mais rápido. Limpar cache, nas Preferências, as apaga.
- **Salas:** nome, apelidos, códigos de quem já esteve nela e data. O convite e a senha ficam cifrados.
- **Amigos:** ID, chaves públicas e último nome. As mensagens que ainda esperam por alguém ficam cifradas, e saem daqui quando chegam.
- **Fotos dos avisos do Windows:** desde a 0.35.1, a foto de quem escreveu fica em uma pasta temporária deste computador, porque o Windows só a lê de um arquivo. O programa apaga a pasta ao abrir e ao fechar.
- **Servidores de grupo:** endereço, nome, chave pública e a última mensagem lida de cada canal. Dos que você criou, também a configuração, cifrada.
- **Pessoas com quem você falou:** último apelido, data, volume, código e se está bloqueada.
- **Registro das conversas:** cifrado, em `Record`, apagado sozinho depois de 6 meses.
- **Registro das conexões:** cada passo ao entrar em uma chamada, em `conexao.log`, para descobrir por que uma ligação falhou. Tem só a primeira metade dos endereços, e nenhum nome, convite ou mensagem. Anota também se o som do microfone chegou com falhas, e nunca o que ele captou. Não é enviado a ninguém.
- **Registro de falha:** se o programa cair, o motivo e os últimos comandos usados, em `falha.txt`. Sai sem mensagens, nomes, convites nem IP, e só vai a alguém se você o mandar.
- **A chave deste computador:** cifrada. Quem conversa com você recebe só a parte pública, e com ela reconhece você da próxima vez.

No Windows, quem cifra é o próprio sistema, e só a sua conta abre. No Linux e no Mac, é uma chave em `~/.config/Nekoyobu/key`, que só a sua conta lê.

Voz, telas e câmeras não são gravadas. Um arquivo só é recebido se você aceitar. A exceção são as imagens de até 10 MB que amigos e pessoas já conhecidas mandam no chat. Elas chegam sozinhas para aparecer na conversa, em uma pasta temporária apagada quando você sai da sala.

### No celular

O app de Android segue esta mesma política. O que muda:

- **Onde fica:** no espaço do próprio app, que os outros não leem. A chave que cifra está no cofre de chaves do Android. Fica fora da cópia de segurança do Google. Desinstalar apaga tudo.
- **No carro:** desde a 0.37.2, com o celular ligado ao Android Auto, o app entrega a ele o nome das salas de voz, de quem está nelas e dos amigos online, com as fotos, para aparecerem na tela do carro. O Android Auto é do Google. Nenhum outro app recebe essa lista.
- **Permissões:** microfone, para falar. Câmera, para aparecer em uma chamada e para ler o QR que traz a sua conta. Notificações, para avisar de mensagens e chamadas. Cada uma é pedida quando faz falta, e dá para negar.
- **Com o app fechado,** ele continua ligado aos servidores de grupo e espera pelos seus amigos, para os avisos chegarem. Não usa o serviço de notificações do Google. Em uma chamada, o aviso dela aparece também na tela bloqueada.
- **Versões novas** vêm do GitHub, como no computador, e só se instalam quando você toca.

## Seus direitos

A LGPD (art. 18) garante que você possa confirmar, ver, corrigir, levar e apagar os seus dados. Como eles ficam com você, dá para fazer isso sem pedir a ninguém:

- **Ver e copiar:** Preferências, Privacidade, Abrir pasta.
- **Recuperar depois de perder o computador:** Preferências, Meu perfil, Recuperação do perfil. O mesmo lugar a desativa, e apaga a cópia. Quem tiver o código de recuperação entra na sua conta: não o mostre a ninguém.
- **Levar para outro computador:** Preferências, Meu perfil, Exportar perfil. O arquivo é cifrado e leva o ID, o nome, a foto, o banner, o efeito, os amigos, os bloqueios e as salas. Quem tiver o arquivo e o código pode se passar por você.
- **Usar em mais de um computador:** Preferências, Meu perfil, Vincular computador. O arquivo é cifrado e leva o mesmo que o de exportar. O nome de cada computador fica só nos seus. Seus amigos e os servidores recebem uma chave de cada um, que não diz o nome nem o modelo, para recusar o que você desvincular. Desvincular não apaga o que já está salvo no outro computador.
- **Corrigir:** nome, foto, banner e efeito em Preferências, Meu perfil.
- **Apagar o registro:** feche o programa e apague a pasta `Record`, que fica com os outros dados. Não há botão para apagar tudo, para ninguém perder uma prova sem querer.
- **Apagar a conversa com um amigo:** botão direito no amigo, Apagar conversa. Ela sai da tela e do registro de todos os seus dispositivos, de cada um quando ele abrir, e deixa de servir de prova.
- **Remover o perfil de um dispositivo:** desde a 0.37.2, em Meu perfil, Área perigosa. Apaga dele o perfil e o registro das conversas.
- **Excluir o perfil:** no mesmo lugar, com o código de recuperação. Ele some 45 dias depois, e até lá qualquer um dos seus dispositivos cancela. Quem faz isso é um dispositivo seu, na primeira vez que abrir com internet depois do prazo: sai dos servidores de grupo, apaga o que você escreveu neles, se você pedir, apaga o que há nos servidores do projeto e, por fim, tudo o que há nele. O pedido, cifrado, fica mais um mês nos servidores do projeto, para os seus outros dispositivos fazerem o mesmo ao abrir. Se nenhum abrir, o que está nos servidores do projeto some nos prazos de sempre, e o que está nos servidores de grupo continua neles. Os servidores que você criou e o que já chegou a outras pessoas não somem.
- **Apagar tudo:** feche o programa e apague a pasta `Nekoyobu` indicada acima.

Não é possível apagar, daqui, a cópia que está no computador de outra pessoa: ela some sozinha em 6 meses. Para pedidos sobre os servidores do projeto, use o contato acima. A resposta vem em até 15 dias. Você também pode reclamar à Autoridade Nacional de Proteção de Dados (ANPD).

## Crianças e adolescentes

O programa não é feito para crianças. Menores de 18 anos só podem usar com autorização e acompanhamento de um responsável.

## Segurança

A chamada é cifrada entre os computadores, os convites passam lacrados pelos servidores, e as atualizações são assinadas. Se houver um incidente que possa causar dano, o autor avisa na página do projeto e comunica a ANPD.

## Mudanças

A história deste texto fica no [repositório](https://github.com/gabrielmaierbr/Nekoyobu/commits/main/PRIVACY.md). Mudanças importantes aparecem no programa antes de você continuar usando.
