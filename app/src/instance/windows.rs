//! Le transport Windows de l'instance unique : un tube nommé propre au dossier
//! du point de rendez-vous (`Endpoint::pipe_name`), une ligne par ordre et par
//! réponse, comme la socket Unix.
//!
//! La principale garde une seule instance du tube, créée avec
//! `FILE_FLAG_FIRST_PIPE_INSTANCE` et une instance au plus : aucun autre
//! processus ne peut créer le tube avant elle ni y ajouter une instance pour
//! intercepter les clients. Elle sert un client à la fois, puis le déconnecte
//! et réutilise la même instance : le nom ne disparaît jamais tant qu'elle vit.
//! Les lectures et écritures passent par `OVERLAPPED`, pour qu'une échéance les
//! arrête : un client muet ne bloque pas la principale plus de `SERVER_IO`.
//!
//! La sécurité : le tube reçoit une DACL protégée qui ne donne l'accès qu'au
//! SID de l'utilisateur courant (rien pour Everyone, l'anonyme ni les autres
//! comptes ; la DACL par défaut donnerait la lecture à Everyone).
//! `PIPE_REJECT_REMOTE_CLIENTS` refuse les clients d'un autre poste. Chaque
//! pair vérifie en plus que l'autre processus tourne sous le même SID : le
//! client avant d'envoyer quoi que ce soit, le serveur avant de lire.

use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_IO_PENDING,
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcess, OpenProcessToken, WaitForSingleObject, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

use super::protocol::{Answer, Order};
use super::{answer_of, pipe_name, read_line, remaining, reply_to, Endpoint};

/// Le temps qu'un client connecté peut prendre pour envoyer sa ligne, puis
/// pour recevoir la réponse (le même rôle que sous Unix).
const SERVER_IO: Duration = Duration::from_secs(2);

/// L'intervalle entre deux essais de connexion du client.
const RETRY: Duration = Duration::from_millis(50);

/// La taille des tampons du tube, dans chaque sens.
const BUFFER: u32 = 4096;

/// Les essais de `bind` quand le nom est pris : la principale précédente peut
/// avoir rendu le verrou un instant avant de fermer son tube.
const BIND_TRIES: u32 = 5;

/// Une extrémité du tube ouverte en `FILE_FLAG_OVERLAPPED`, avec l'événement
/// qui signale la fin de ses opérations. Les deux handles se ferment au drop.
#[derive(Debug)]
struct Pipe {
    handle: OwnedHandle,
    event: OwnedHandle,
}

impl Pipe {
    fn new(handle: OwnedHandle) -> io::Result<Pipe> {
        // SAFETY : pas d'attributs de sécurité ni de nom (pointeurs nuls
        // permis) ; un événement à remise à zéro manuelle, comme le demandent
        // les opérations `OVERLAPPED`.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY : `event` vient d'être créé, il est valide et n'appartient à
        // personne d'autre.
        let event = unsafe { OwnedHandle::from_raw_handle(event) };
        Ok(Pipe { handle, event })
    }

    fn raw(&self) -> HANDLE {
        self.handle.as_raw_handle()
    }

    /// Lance une opération `OVERLAPPED` par `start` et attend sa fin jusqu'à
    /// `deadline` (sans fin pour `None`). À l'échéance, l'opération est
    /// annulée et attendue : au retour, le noyau ne touche plus ni
    /// l'`OVERLAPPED` ni le tampon passé à `start`. Rend le nombre d'octets
    /// transférés, ou l'erreur Windows de l'opération.
    fn overlapped(
        &self,
        deadline: Option<Instant>,
        start: impl FnOnce(*mut OVERLAPPED) -> i32,
    ) -> io::Result<u32> {
        // SAFETY : `OVERLAPPED` est une structure C dont les zéros sont l'état
        // initial attendu par Windows.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.event.as_raw_handle();
        // Un seul pointeur pour toute l'opération : `ov` n'est plus touché
        // directement tant qu'elle peut être en cours.
        let ov = &raw mut ov;
        if start(ov) == 0 {
            // SAFETY : aucune précondition.
            let code = unsafe { GetLastError() };
            if code != ERROR_IO_PENDING {
                // L'opération n'a pas démarré : rien n'est en cours.
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            let wait = match deadline {
                None => INFINITE,
                Some(deadline) => match remaining(deadline) {
                    // Arrondi au-dessus, et jamais `INFINITE` par accident.
                    Ok(left) => left
                        .as_millis()
                        .saturating_add(1)
                        .min(u128::from(INFINITE - 1)) as u32,
                    Err(_) => 0,
                },
            };
            // SAFETY : `self.event` est un événement valide, possédé par
            // `self`.
            if unsafe { WaitForSingleObject(self.event.as_raw_handle(), wait) } != WAIT_OBJECT_0 {
                // Échéance passée (ou attente ratée) : annuler cette seule
                // opération. Si elle s'est achevée entre-temps, l'annulation
                // ne fait rien et le résultat ci-dessous est un succès.
                // SAFETY : `ov` pointe sur l'`OVERLAPPED` de l'opération en
                // cours sur ce handle, toujours vivant.
                unsafe { CancelIoEx(self.raw(), ov) };
                let mut done = 0u32;
                // SAFETY : attente bloquante (`bWait` vrai) de la fin de
                // l'opération annulée ; `ov` et `done` vivent jusqu'au retour.
                let ok = unsafe { GetOverlappedResult(self.raw(), ov, &mut done, 1) };
                return if ok != 0 {
                    Ok(done)
                } else {
                    Err(io::Error::from(io::ErrorKind::TimedOut))
                };
            }
        }
        let mut done = 0u32;
        // SAFETY : l'opération est finie (succès immédiat ou événement
        // signalé) ; `bWait` vrai par prudence, `ov` et `done` sont vivants.
        if unsafe { GetOverlappedResult(self.raw(), ov, &mut done, 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(done)
    }

    /// Lit avant `deadline` ; `Ok(0)` quand le pair a fermé.
    fn read(&self, buf: &mut [u8], deadline: Instant) -> io::Result<usize> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let ptr = buf.as_mut_ptr();
        // SAFETY : `ptr` désigne `len` octets de `buf`, emprunté pendant tout
        // l'appel ; `overlapped` ne rend la main qu'une fois l'opération finie
        // ou annulée. Le nombre lu vient de `GetOverlappedResult` (pointeur
        // nul permis en `OVERLAPPED`).
        let read = self.overlapped(Some(deadline), |ov| unsafe {
            ReadFile(self.raw(), ptr, len, std::ptr::null_mut(), ov)
        });
        match read {
            Ok(n) => Ok(n as usize),
            Err(e) if is_closed(&e) => Ok(0),
            Err(e) => Err(e),
        }
    }

    /// Écrit tout `bytes` avant `deadline`.
    fn write_all(&self, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
            let ptr = bytes.as_ptr();
            // SAFETY : comme pour `read`, `ptr` désigne `len` octets empruntés
            // jusqu'à la fin de l'opération.
            let n = self.overlapped(Some(deadline), |ov| unsafe {
                WriteFile(self.raw(), ptr, len, std::ptr::null_mut(), ov)
            })?;
            if n == 0 {
                return Err(io::Error::from(io::ErrorKind::WriteZero));
            }
            bytes = &bytes[n as usize..];
        }
        Ok(())
    }
}

/// Le pair a fermé le tube : une fin de flux, pas une erreur.
fn is_closed(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error().map(|c| c as u32),
        Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED)
    )
}

/// Un tube dont chaque lecture s'arrête à `deadline` : un envoi goutte à
/// goutte ne repousse pas l'échéance.
struct Deadline<'a> {
    pipe: &'a Pipe,
    deadline: Instant,
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        remaining(self.deadline)?;
        self.pipe.read(buf, self.deadline)
    }
}

/// Le nom en UTF-16 terminé par un zéro.
fn wide(name: &str) -> Vec<u16> {
    OsStr::new(name).encode_wide().chain(Some(0)).collect()
}

/// L'instance du tube de la principale.
#[derive(Debug)]
pub struct Server {
    pipe: Pipe,
    /// Le SID de l'utilisateur, le seul admis comme client.
    sid: String,
}

impl Server {
    /// Crée la première et seule instance du tube, accessible au seul
    /// utilisateur courant. `AddrInUse` si un autre processus tient encore un
    /// tube de ce nom après quelques essais.
    pub fn bind(endpoint: &Endpoint) -> io::Result<Server> {
        let sid = current_sid()?;
        let name = pipe_name(&endpoint.dir, &sid);
        let descriptor = Descriptor::user_only(&sid)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let wide_name = wide(&name);
        let mut tries = 0;
        let handle = loop {
            // SAFETY : `wide_name` est une chaîne UTF-16 terminée par un zéro,
            // `attributes` et le descripteur qu'il désigne vivent pendant
            // l'appel (le système en copie la DACL).
            let handle = unsafe {
                CreateNamedPipeW(
                    wide_name.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    BUFFER,
                    BUFFER,
                    0,
                    &attributes,
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                break handle;
            }
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
                return Err(e);
            }
            tries += 1;
            if tries >= BIND_TRIES {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    dysflow::tr!(
                        en = "Another process already holds the pipe {}",
                        fr = "Un autre processus tient déjà le tube {}",
                        name
                    ),
                ));
            }
            std::thread::sleep(RETRY);
        };
        // SAFETY : `handle` vient d'être créé, il est valide et n'appartient à
        // personne d'autre.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok(Server {
            pipe: Pipe::new(handle)?,
            sid,
        })
    }

    /// Traite les clients un à un, sans fin.
    pub fn run(self, sink: impl Fn(Order) -> Answer) {
        loop {
            // SAFETY : `ConnectNamedPipe` sur l'instance possédée par
            // `self.pipe`, avec l'`OVERLAPPED` que fournit `overlapped`.
            let connected = match self
                .pipe
                .overlapped(None, |ov| unsafe { ConnectNamedPipe(self.pipe.raw(), ov) })
            {
                Ok(_) => true,
                // Le client s'est connecté avant l'appel : réussi.
                Err(e) => e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32),
            };
            if connected {
                // Un client d'un autre compte (ou dont le compte ne se lit
                // pas) est déconnecté sans être lu. Un client raté (fermé,
                // trop lent) ne concerne que lui.
                if self.client_is_ours() {
                    let _ = serve_one(&self.pipe, &sink);
                }
            } else {
                // Par exemple un client déjà reparti (`ERROR_NO_DATA`) : la
                // déconnexion ci-dessous remet l'instance à l'écoute ; ne pas
                // tourner à vide.
                std::thread::sleep(RETRY);
            }
            // SAFETY : l'instance possédée par `self.pipe` ; sans client, la
            // fonction échoue sans effet.
            unsafe { DisconnectNamedPipe(self.pipe.raw()) };
        }
    }

    /// Le client connecté tourne sous le SID de la principale.
    fn client_is_ours(&self) -> bool {
        let mut pid = 0u32;
        // SAFETY : l'instance possédée par `self.pipe`, connectée ; `pid` vit
        // pendant l'appel.
        if unsafe { GetNamedPipeClientProcessId(self.pipe.raw(), &mut pid) } == 0 {
            return false;
        }
        process_sid(pid).is_ok_and(|sid| sid == self.sid)
    }
}

fn serve_one(pipe: &Pipe, sink: &impl Fn(Order) -> Answer) -> io::Result<()> {
    let line = read_line(Deadline {
        pipe,
        deadline: Instant::now() + SERVER_IO,
    })?;
    let reply = reply_to(line, sink);
    let deadline = Instant::now() + SERVER_IO;
    pipe.write_all(format!("{reply}\n").as_bytes(), deadline)?;
    // `DisconnectNamedPipe` jetterait la réponse que le client n'a pas encore
    // lue : attendre qu'il ferme (il ferme après l'avoir lue), en jetant ce
    // qu'il enverrait encore (le reste d'une ligne trop longue), jusqu'à
    // l'échéance au plus. `FlushFileBuffers` n'aurait pas d'échéance.
    let mut rest = [0u8; 512];
    while pipe.read(&mut rest, deadline)? > 0 {}
    Ok(())
}

/// Le client de la seconde instance.
#[derive(Debug)]
pub struct Client {
    name: String,
    /// Le SID de l'utilisateur, le seul admis comme serveur.
    sid: String,
}

impl Client {
    pub fn new(endpoint: &Endpoint) -> io::Result<Client> {
        let sid = current_sid()?;
        Ok(Client {
            name: pipe_name(&endpoint.dir, &sid),
            sid,
        })
    }

    /// Se connecte (la principale peut être entre le verrou et son tube, ou
    /// occupée par un autre client), écrit la ligne et lit la réponse, le
    /// tout en `timeout` au plus.
    pub fn send(&self, line: &str, timeout: Duration) -> io::Result<Answer> {
        // La principale doit pouvoir passer au premier plan pour `Show`.
        // SAFETY : aucune précondition ; un échec ne change rien à l'ordre.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let deadline = Instant::now() + timeout;
        let pipe = connect(&self.name, deadline)?;
        // Rien ne part vers un serveur d'un autre compte.
        if !server_is(&pipe, &self.sid) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                dysflow::tr!(
                    en = "The pipe {} is held by another account",
                    fr = "Le tube {} est tenu par un autre compte",
                    self.name
                ),
            ));
        }
        pipe.write_all(format!("{line}\n").as_bytes(), deadline)?;
        answer_of(read_line(Deadline {
            pipe: &pipe,
            deadline,
        })?)
    }
}

fn connect(name: &str, deadline: Instant) -> io::Result<Pipe> {
    let wide_name = wide(name);
    loop {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            // Le serveur peut seulement identifier ce client, jamais agir en
            // son nom.
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(name);
        let e = match opened {
            Ok(file) => return Pipe::new(OwnedHandle::from(file)),
            Err(e) => e,
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(e);
        }
        if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) {
            // L'instance sert un autre client : attendre qu'elle se libère.
            let wait = left.min(RETRY).as_millis().max(1) as u32;
            // SAFETY : `wide_name` est une chaîne UTF-16 terminée par un zéro,
            // vivante pendant l'appel. Un échec (délai écoulé, tube disparu)
            // se voit au prochain essai, qui attend s'il le faut.
            unsafe { WaitNamedPipeW(wide_name.as_ptr(), wait) };
        } else {
            // Par exemple `ERROR_FILE_NOT_FOUND` : la principale est entre le
            // verrou et son tube.
            std::thread::sleep(left.min(RETRY));
        }
    }
}

/// Le serveur du tube connecté tourne sous `sid`.
fn server_is(pipe: &Pipe, sid: &str) -> bool {
    let mut pid = 0u32;
    // SAFETY : le handle client possédé par `pipe`, connecté ; `pid` vit
    // pendant l'appel.
    if unsafe { GetNamedPipeServerProcessId(pipe.raw(), &mut pid) } == 0 {
        return false;
    }
    process_sid(pid).is_ok_and(|theirs| theirs == sid)
}

/// Le SID, en texte, de l'utilisateur du processus courant.
pub fn current_sid() -> io::Result<String> {
    // SAFETY : un pseudo-handle du processus courant, toujours valide et qu'il
    // ne faut pas fermer.
    token_sid_of(unsafe { GetCurrentProcess() })
}

/// Le SID, en texte, de l'utilisateur du processus `pid`.
fn process_sid(pid: u32) -> io::Result<String> {
    // SAFETY : aucune précondition ; un handle nul signale l'échec.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `process` vient d'être ouvert, il est valide et à nous seuls.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    token_sid_of(process.as_raw_handle())
}

/// Le SID, en texte, de l'utilisateur du jeton du processus `process`.
fn token_sid_of(process: HANDLE) -> io::Result<String> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY : `process` est un handle de processus valide (pseudo-handle ou
    // ouvert en `PROCESS_QUERY_LIMITED_INFORMATION`) ; `token` vit pendant
    // l'appel.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `token` vient d'être ouvert, il est valide et à nous seuls.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut len = 0u32;
    // SAFETY : un tampon nul de taille 0 : l'appel échoue
    // (`ERROR_INSUFFICIENT_BUFFER`) et rend seulement la taille voulue.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut len,
        )
    };
    if (len as usize) < std::mem::size_of::<TOKEN_USER>() {
        return Err(io::Error::last_os_error());
    }
    // Des `u64` pour l'alignement de `TOKEN_USER` (pointeurs).
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY : `buf` offre au moins `len` octets alignés sur 8, vivants
    // pendant l'appel.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buf.as_mut_ptr().cast(),
            len,
            &mut len,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `GetTokenInformation` a écrit un `TOKEN_USER` au début de
    // `buf`, aligné ; son SID pointe dans `buf`, vivant jusqu'à la fin de la
    // conversion.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    sid_text(user.User.Sid)
}

/// Le SID en texte (`S-1-5-21-…`).
fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY : `sid` est un SID valide ; `text` reçoit une chaîne allouée par
    // le système, libérée par `LocalFree` ci-dessous.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `text` est une chaîne UTF-16 terminée par un zéro.
    let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    // SAFETY : les `len` unités avant le zéro final.
    let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    // SAFETY : `text` vient de `ConvertSidToStringSidW` et n'est plus lu.
    unsafe { LocalFree(text.cast()) };
    Ok(value)
}

/// Un descripteur de sécurité alloué par le système, libéré au drop.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    /// Une DACL protégée (sans héritage) qui ne donne tous les droits qu'à
    /// `sid` : aucune autre entrée, donc aucun accès pour Everyone,
    /// l'anonyme ou un autre compte.
    fn user_only(sid: &str) -> io::Result<Descriptor> {
        let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY : `sddl` est une chaîne UTF-16 terminée par un zéro ; la
        // taille rendue est facultative (pointeur nul).
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor(descriptor))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY : alloué par `ConvertStringSecurityDescriptorToSecurityDescriptorW`,
        // libéré une seule fois.
        unsafe { LocalFree(self.0) };
    }
}
