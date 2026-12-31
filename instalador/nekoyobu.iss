; O instalador do Windows: Nekoyobu_Setup.exe. Feito com o Inno Setup 6.
; Uso: ISCC /DVersion=0.22.0 /DSource=<pasta com Nekoyobu.exe e as licenças> instalador\nekoyobu.iss
;
; Só para mim: na pasta da pessoa, sem pedir administrador. Para todos: em Arquivos de Programas.
; A conta e as conversas ficam onde o programa portátil as deixa, e desinstalar não as apaga.

#ifndef Version
  #error Falta /DVersion
#endif
#ifndef Source
  #error Falta /DSource
#endif
#define Name "Nekoyobu"
#define Program "Nekoyobu.exe"
; O componente da Microsoft que o Aeri usa. Vem dela, e só se faltar: a GPL não deixa levá-lo junto.
; O endereço é o de uma versão só, e o resumo dela é conferido aqui e em .github/workflows/windows.yml.
#define Runtime "https://download.visualstudio.microsoft.com/download/pr/c5d455ba-0384-409f-a5c4-c8faba4b0205/7ACA0477C32519E54D888102ECF02495C8C05F83D61858A73BF75958DDC29835/VC_redist.x64.exe"
#define RuntimeSum "7aca0477c32519e54d888102ecf02495c8c05f83d61858a73bf75958ddc29835"

[Setup]
; Nunca muda: é por ele que o Windows sabe que é o mesmo programa. O programa também o lê, em
; crates/window/src/shared.rs.
AppId={{7E3C5B0A-52B1-4C8F-9B57-9D0B7C6E4A21}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher={#Name}
AppPublisherURL=https://nekoyobu.gmaier.com.br/
AppSupportURL=https://nekoyobu.gmaier.com.br/
VersionInfoVersion={#Version}
DefaultDirName={autopf}\{#Name}
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename=Nekoyobu_Setup
SetupIconFile=..\assets\brand\Nekoyobu.ico
UninstallDisplayIcon={app}\{#Program}
UninstallDisplayName={#Name}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; Aberto, ele pode estar em uma chamada: quem fecha é a pessoa.
AppMutex=Nekoyobu-unico,BandoLargo-unico
CloseApplications=no
ShowLanguageDialog=auto

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[CustomMessages]
ptbr.NoMedia=Este Windows não tem os Recursos de Mídia, e o Nekoyobu não abre sem eles.%n%nEm Configurações, Sistema, Recursos opcionais, adicione “Pacote de Recursos de Mídia” e reinicie o computador.%n%nInstalar mesmo assim?
en.NoMedia=This Windows has no Media Features, and Nekoyobu cannot open without them.%n%nIn Settings, System, Optional features, add “Media Feature Pack” and restart the computer.%n%nInstall anyway?
es.NoMedia=Este Windows no tiene las Características multimedia, y Nekoyobu no se abre sin ellas.%n%nEn Configuración, Sistema, Características opcionales, añade “Media Feature Pack” y reinicia el equipo.%n%n¿Instalar de todos modos?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Source}\{#Program}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
; Quem toca a rádio, com a licença dele.
Source: "{#Source}\Aeri\*"; DestDir: "{app}\Aeri"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Program}"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Program}"; Tasks: desktopicon

[Run]
; Para todos, a pessoa já deu a permissão: o Windows não precisa perguntar de novo na primeira voz.
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""{#Name}"" program=""{app}\{#Program}"""; Flags: runhidden; Check: IsAdminInstallMode
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""{#Name}"" dir=in action=allow program=""{app}\{#Program}"" enable=yes profile=any"; Flags: runhidden; Check: IsAdminInstallMode
Filename: "{app}\{#Program}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""{#Name}"" program=""{app}\{#Program}"""; Flags: runhidden; RunOnceId: "firewall"; Check: IsAdminInstallMode

[UninstallDelete]
; O que o programa baixa para se atualizar.
Type: filesandordirs; Name: "{app}\Nekoyobu-atualizacao"
; Uma atualização pode ter posto aqui o que o instalador não anotou.
Type: filesandordirs; Name: "{app}\Aeri"
Type: dirifempty; Name: "{app}"

[Code]
var
  Page: TDownloadWizardPage;

function HasRuntime: Boolean;
begin
  Result := FileExists(ExpandConstant('{sys}\vcruntime140.dll'))
    and FileExists(ExpandConstant('{sys}\vcruntime140_1.dll'));
end;

procedure InitializeWizard;
begin
  Page := CreateDownloadPage(SetupMessage(msgWizardPreparing), 'Microsoft Visual C++', nil);
end;

{ Sem internet, ou se a pessoa parar: só a rádio fica sem funcionar, e ela mesma avisa. }
function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID <> wpReady) or HasRuntime then
    Exit;
  Page.Clear;
  Page.Add('{#Runtime}', 'vc_redist.x64.exe', '{#RuntimeSum}');
  Page.Show;
  try
    try
      Page.Download;
    except
      Log(GetExceptionMessage);
    end;
  finally
    Page.Hide;
  end;
end;

{ É para o computador todo: o Windows pede a permissão, com o nome da Microsoft. }
procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
  Installer: String;
begin
  Installer := ExpandConstant('{tmp}\vc_redist.x64.exe');
  if (CurStep = ssPostInstall) and FileExists(Installer) then
    if not ShellExec('runas', Installer, '/install /quiet /norestart', '', SW_HIDE, ewWaitUntilTerminated, Code) then
      Log(SysErrorMessage(Code));
end;

function InitializeSetup: Boolean;
begin
  Result := True;
  { Só falta nas edições N do Windows. }
  if not FileExists(ExpandConstant('{sys}\mfplat.dll')) then
    Result := SuppressibleMsgBox(CustomMessage('NoMedia'), mbConfirmation, MB_YESNO, IDYES) = IDYES;
end;

{ Abrir com o computador, se for este programa que abre. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Line: String;
begin
  if Step <> usPostUninstall then
    Exit;
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', '{#Name}', Line)
    and (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Line)) > 0) then
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', '{#Name}');
  { O nome e o ícone com que os avisos aparecem. O programa os escreve de novo, se for aberto. }
  RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\AppUserModelId\{#Name}');
end;
