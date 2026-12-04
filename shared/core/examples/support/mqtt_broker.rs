//! Loopback-only MQTT 3.1.1 fixture for the device lab and transport integration tests.
//! No production broker code is included in the application.
use std::{collections::{BTreeMap,HashSet}, io::{Read, Write}, net::{TcpListener, TcpStream,Shutdown}, sync::{Arc, Mutex, mpsc}, thread};

#[derive(Default)]
struct State {
    next: u64,
    clients: BTreeMap<u64, (mpsc::Sender<Vec<u8>>, Vec<String>)>,
    retained: BTreeMap<String, Vec<u8>>,
    sockets: BTreeMap<u64,TcpStream>,
    names: BTreeMap<u64,String>,
    blocked: HashSet<String>,
    disconnect_publications: HashSet<String>,
    publications: Vec<String>,
}

pub struct Broker { pub port: u16, _state: Arc<Mutex<State>> }
impl Broker {
    #[allow(dead_code)]
    pub fn retained_payload(&self,topic:&str)->Option<Vec<u8>> { self._state.lock().unwrap().retained.get(topic).cloned() }
    #[allow(dead_code)]
    pub fn publication_count(&self,topic:&str)->usize { self._state.lock().unwrap().publications.iter().filter(|t|t.as_str()==topic).count() }
    #[allow(dead_code)]
    pub fn disconnect_on_next_publish(&self,topic:String) { self._state.lock().unwrap().disconnect_publications.insert(topic); }
    #[allow(dead_code)]
    pub fn cancel_disconnect_on_publish(&self, topic: &str) { self._state.lock().unwrap().disconnect_publications.remove(topic); }
    #[allow(dead_code)]
    pub fn pause_device(&self,device:&str) {
        let prefix=format!("dp-{}-",device.chars().take(12).collect::<String>());
        let mut state=self._state.lock().unwrap();state.blocked.insert(prefix.clone());
        for (id,name) in &state.names { if name.starts_with(&prefix) { if let Some(socket)=state.sockets.get(id) { let _=socket.shutdown(Shutdown::Both); } } }
    }
    #[allow(dead_code)]
    pub fn resume_device(&self,device:&str) { let prefix=format!("dp-{}-",device.chars().take(12).collect::<String>());self._state.lock().unwrap().blocked.remove(&prefix); }
    pub fn start(port: u16) -> std::io::Result<Self> {
        let listener=TcpListener::bind(("127.0.0.1",port))?;
        let port=listener.local_addr()?.port();
        let state=Arc::new(Mutex::new(State::default())); let shared=state.clone();
        thread::spawn(move || { for stream in listener.incoming().flatten() {
            let state=shared.clone(); thread::spawn(move || { let _=client(stream,state); });
        }});
        Ok(Self { port, _state:state })
    }
}

fn packet(head:u8, body:&[u8]) -> Vec<u8> {
    let mut out=vec![head]; let mut len=body.len();
    loop { let mut b=(len%128) as u8; len/=128; if len>0 {b|=128;} out.push(b); if len==0 {break;} }
    out.extend_from_slice(body);out
}
fn publication(topic:&str, payload:&[u8], retained:bool)->Vec<u8> {
    let mut body=(topic.len() as u16).to_be_bytes().to_vec();body.extend_from_slice(topic.as_bytes());body.extend_from_slice(payload);
    packet(if retained {0x31}else{0x30},&body)
}
fn matches(filter:&str, topic:&str)->bool {
    let f:Vec<_>=filter.split('/').collect();let t:Vec<_>=topic.split('/').collect();
    f.len()==t.len() && f.iter().zip(t.iter()).all(|(a,b)|*a=="+"||a==b)
}
fn string(body:&[u8], at:&mut usize)->std::io::Result<String> {
    if *at+2>body.len(){return Err(std::io::ErrorKind::InvalidData.into());}
    let len=u16::from_be_bytes([body[*at],body[*at+1]]) as usize;*at+=2;
    if *at+len>body.len(){return Err(std::io::ErrorKind::InvalidData.into());}
    let s=std::str::from_utf8(&body[*at..*at+len]).map_err(|_|std::io::ErrorKind::InvalidData)?.to_string();*at+=len;Ok(s)
}
fn client(mut stream:TcpStream, shared:Arc<Mutex<State>>)->std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut writer=stream.try_clone()?;let(tx,rx)=mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {for data in rx {if writer.write_all(&data).is_err(){break;}}});
    let id={let mut state=shared.lock().unwrap();state.next+=1;let id=state.next;state.clients.insert(id,(tx.clone(),Vec::new()));state.sockets.insert(id,stream.try_clone()?);id};
    let result=(||->std::io::Result<()> {loop {
        let mut h=[0u8;1];stream.read_exact(&mut h)?;
        let mut len=0usize;let mut mult=1usize;
        for _ in 0..4 {let mut b=[0];stream.read_exact(&mut b)?;len+=(b[0]&127)as usize*mult;if b[0]&128==0{break;}mult*=128;}
        if len>8*1024*1024{return Err(std::io::ErrorKind::InvalidData.into());}
        let mut body=vec![0;len];stream.read_exact(&mut body)?;
        match h[0]>>4 {
            1=>{
                let mut at=0;let _=string(&body,&mut at)?;at+=4;let name=string(&body,&mut at)?;
                let mut state=shared.lock().unwrap();
                if state.blocked.iter().any(|prefix|name.starts_with(prefix)) { return Err(std::io::ErrorKind::ConnectionAborted.into()); }
                state.names.insert(id,name);let _=tx.send(vec![0x20,2,0,0]);
            }
            8=>{
                if body.len()<2{return Err(std::io::ErrorKind::InvalidData.into());}
                let mut at=2;let mut filters=Vec::new();
                while at<body.len(){let filter=string(&body,&mut at)?;if at>=body.len(){return Err(std::io::ErrorKind::InvalidData.into());}at+=1;filters.push(filter);}
                let mut state=shared.lock().unwrap();
                for filter in &filters {for(topic,payload)in &state.retained {if matches(filter,topic){let _=tx.send(publication(topic,payload,true));}}}
                if let Some((_,subs))=state.clients.get_mut(&id){subs.extend(filters.iter().cloned());}
                let mut response=body[0..2].to_vec();response.extend(std::iter::repeat(1).take(filters.len()));let _=tx.send(packet(0x90,&response));
            }
            3=>{
                let mut at=0;let topic=string(&body,&mut at)?;let qos=(h[0]>>1)&3;
                let pid=if qos>0 {if at+2>body.len(){return Err(std::io::ErrorKind::InvalidData.into());}let p=[body[at],body[at+1]];at+=2;Some(p)}else{None};
                let payload=body[at..].to_vec();let mut state=shared.lock().unwrap();
                state.publications.push(topic.clone());
                if h[0]&1!=0 {if payload.is_empty(){state.retained.remove(&topic);}else{state.retained.insert(topic.clone(),payload.clone());}}
                let outgoing=publication(&topic,&payload,false);
                for(sender,filters)in state.clients.values(){if filters.iter().any(|f|matches(f,&topic)){let _=sender.send(outgoing.clone());}}
                if state.disconnect_publications.remove(&topic) {
                    if let Some(name)=state.names.get(&id).cloned() { if let Some((prefix,_))=name.rsplit_once('-') { state.blocked.insert(format!("{prefix}-")); } }
                    if let Some(socket)=state.sockets.get(&id) { let _=socket.shutdown(Shutdown::Both); }
                    return Err(std::io::ErrorKind::ConnectionAborted.into());
                }
                if let Some(pid)=pid {let _=tx.send(vec![0x40,2,pid[0],pid[1]]);}
            }
            10=>{if body.len()>=2 {let mut at=2;while at<body.len(){let filter=string(&body,&mut at)?;if let Some((_,subs))=shared.lock().unwrap().clients.get_mut(&id){subs.retain(|s|*s!=filter);}}let _=tx.send(vec![0xb0,2,body[0],body[1]]);}}
            12=>{let _=tx.send(vec![0xd0,0]);}
            14=>break,
            _=>{}
        }
    }Ok(())})();
    { let mut state=shared.lock().unwrap();state.clients.remove(&id);state.sockets.remove(&id);state.names.remove(&id); }result
}
