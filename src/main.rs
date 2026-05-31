use std::io::{stdin, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

mod protocol;
use protocol::{Packet, PacketTypes, PacketFragment, PacketAssembler};

const VERSION: &str = "v0.2";
const CHUNK_SIZE: usize = 4096;

struct Opponent {
    ip_addr: String,
    port: u16,
    pub_key: String,
    priv_key: String,
}

fn bind_recv(port: u16) -> Result<TcpListener, ()> {
    let addr = format!("0.0.0.0:{}", port);
    let listener = TcpListener::bind(&addr);
    match listener {
        Ok(listener) => Ok(listener),
        Err(e) => {
            println!("[ERROR] Не удалось открыть порт {}: {}", addr, e);
            Err(())
        }
    }
}

fn connect_to_opponent(host_addr: String, host_port: u16) -> Result<TcpStream, bool> {
    let stream = TcpStream::connect(format!("{}:{}", host_addr, host_port));
    match stream {
        Ok(stream) => Ok(stream),
        Err(e) => {
            println!("[ERROR] Не удалось подключиться к {}:{}: {}", host_addr, host_port, e);
            Err(false)
        }
    }
}

fn send_packet(stream: &mut TcpStream, packet: &Packet) -> Result<(), String> {
    let fragments_or_packet = packet.fragmentation();
    
    match fragments_or_packet {
        protocol::FragmentsOrPacket::Packet(_) => {
            let data = packet.serialize();
            send_data_with_length(stream, &data)?;
            println!("[INFO] Отправлен пакет размером {} байт", data.len());
        }
        protocol::FragmentsOrPacket::Fragments(fragments) => {
            println!("[INFO] Отправка {} фрагментов...", fragments.len());
            for fragment in &fragments {
                let data = fragment.serialize();
                send_data_with_length(stream, &data)?;
            }
            println!("[INFO] Все фрагменты отправлены");
        }
    }
    
    stream.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn send_data_with_length(stream: &mut TcpStream, data: &[u8]) -> Result<(), String> {
    let len = data.len() as u32;
    stream.write_all(&len.to_be_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(data).map_err(|e| e.to_string())?;
    Ok(())
}

fn receive_data_with_length(stream: &mut TcpStream) -> Result<Vec<u8>, String> {
    let mut len_bytes = [0u8; 4];
    stream.read_exact(&mut len_bytes).map_err(|e| e.to_string())?;
    let len = u32::from_be_bytes(len_bytes) as usize;
    
    let mut data = vec![0u8; len];
    stream.read_exact(&mut data).map_err(|e| e.to_string())?;
    
    Ok(data)
}

fn receive_packet(stream: &mut TcpStream) -> Result<Packet, String> {
    let mut assembler = PacketAssembler::new();
    
    let received_data = receive_data_with_length(stream)?;
    
    match Packet::deserialize(&received_data) {
        Ok(packet) => {
            println!("[INFO] Получен пакет размером {} байт", received_data.len());
            return Ok(packet);
        }
        Err(_) => {
            match PacketFragment::deserialize(&received_data) {
                Ok(fragment) => {
                    assembler.add_fragment(fragment);
                    println!("[INFO] Получен фрагмент 1");
                }
                Err(e) => return Err(format!("Ошибка парсинга: {}", e)),
            }
        }
    }
    
    loop {
        let received_data = receive_data_with_length(stream)?;
        match PacketFragment::deserialize(&received_data) {
            Ok(fragment) => {
                assembler.add_fragment(fragment);
                println!("[INFO] Получен фрагмент {}/{}", 
                    assembler.fragments.len(), 
                    assembler.expected_count.unwrap_or(0));
                
                if assembler.is_complete() {
                    break;
                }
            }
            Err(e) => return Err(format!("Ошибка парсинга фрагмента: {}", e)),
        }
    }
    
    let assembled_data = assembler.assemble()?;
    Packet::deserialize(&assembled_data)
}

fn print_packet_info(packet: &Packet) {
    println!("\n=== ИНФОРМАЦИЯ О ПАКЕТЕ ===");
    println!("  ID: {}", packet.packet_id);
    println!("  Тип: {:?}", PacketTypes::from_u8(packet.packet_type));
    println!("  MIME: {}", packet.content_type);
    println!("  Размер: {} байт ({:.2} KB)", packet.data_len, packet.data_len as f64 / 1024.0);
    println!("  Hash: {}", packet.packet_hash);
    if let Some(ref filename) = packet.filename {
        println!("  Файл: {}", filename);
    }
    println!("===========================\n");
}

fn handle_server(listener: TcpListener) {
    let local_addr = listener.local_addr().unwrap();
    println!("\n[INFO] Сервер запущен на {}:{}", local_addr.ip(), local_addr.port());
    println!("[INFO] Ожидание подключений...\n");
    
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let peer_addr = stream.peer_addr().unwrap();
                println!("\n[INFO] Подключился клиент: {}\n", peer_addr);
                
                thread::spawn(move || {
                    handle_connection(stream);
                });
            }
            Err(e) => println!("[ERROR] Ошибка подключения: {}", e),
        }
    }
}

fn handle_connection(mut stream: TcpStream) {
    println!("\n[INFO] Подключено");
    println!("[INFO] Доступные команды: send_text, send_file, receive, help, exit\n");
    
    loop {
        print!(">> ");
        std::io::stdout().flush().unwrap();
        
        let mut cmd = String::new();
        stdin().read_line(&mut cmd).unwrap();
        let cmd = cmd.trim().to_lowercase();
        
        match cmd.as_str() {
            "send_text" | "1" => {
                println!("Введите текст:");
                let mut text = String::new();
                stdin().read_line(&mut text).unwrap();
                
                let packet = Packet::from_text(text.trim().to_string(), 1);
                match send_packet(&mut stream, &packet) {
                    Ok(_) => println!("[OK] Текст отправлен\n"),
                    Err(e) => println!("[ERROR] {}\n", e),
                }
            }
            "send_file" | "2" => {
                println!("Введите путь к файлу:");
                let mut path = String::new();
                stdin().read_line(&mut path).unwrap();
                let path = path.trim();
                
                match Packet::from_file(path, 1) {
                    Ok(packet) => {
                        println!("[INFO] Файл прочитан: {} ({:.2} KB)", 
                            packet.filename.as_deref().unwrap_or("unknown"),
                            packet.data_len as f64 / 1024.0);
                        
                        match send_packet(&mut stream, &packet) {
                            Ok(_) => println!("[OK] Файл отправлен\n"),
                            Err(e) => println!("[ERROR] {}\n", e),
                        }
                    }
                    Err(e) => println!("[ERROR] Не удалось прочитать файл: {}\n", e),
                }
            }
            "receive" | "3" => {
                println!("[INFO] Ожидание данных...");
                match receive_packet(&mut stream) {
                    Ok(packet) => {
                        print_packet_info(&packet);
                        
                        if packet.content_type.starts_with("text/") {
                            if let Ok(text) = packet.get_data_as_string() {
                                println!("[СОДЕРЖИМОЕ]:\n{}\n", text);
                            }
                        } else {
                            println!("Сохранить в файл? (y/n)");
                            let mut answer = String::new();
                            stdin().read_line(&mut answer).unwrap();
                            
                            if answer.trim().to_lowercase() == "y" {
                                let default_name = packet.filename.as_deref().unwrap_or("received_file");
                                println!("Введите имя файла [{}]:", default_name);
                                let mut filename = String::new();
                                stdin().read_line(&mut filename).unwrap();
                                let filename = filename.trim();
                                let filename = if filename.is_empty() { default_name } else { filename };
                                
                                match packet.save_to_file(filename) {
                                    Ok(_) => println!("[OK] Файл сохранен: {}\n", filename),
                                    Err(e) => println!("[ERROR] Не удалось сохранить: {}\n", e),
                                }
                            }
                        }
                    }
                    Err(e) => println!("[ERROR] {}\n", e),
                }
            }
            "help" | "h" => {
                println!("\n=== ДОСТУПНЫЕ КОМАНДЫ ===");
                println!("  send_text (1) - Отправить текстовое сообщение");
                println!("  send_file (2) - Отправить файл");
                println!("  receive   (3) - Принять данные");
                println!("  help      (h) - Показать эту справку");
                println!("  exit      (q) - Закрыть соединение");
                println!("========================\n");
            }
            "exit" | "quit" | "q" => {
                println!("[INFO] Закрытие соединения");
                break;
            }
            _ => println!("[ERROR] Неизвестная команда. Введите 'help' для справки\n"),
        }
    }
}

fn main() {
    println!("╔═══════════════════════════════════╗");
    println!("║    DATABridge {} - Мульти-мост   ║", VERSION);
    println!("║   Передача любых типов данных     ║");
    println!("╚═══════════════════════════════════╝\n");
    
    println!("1) Запустить сервер");
    println!("2) Подключиться к серверу");
    println!("3) Выход");
    print!("\n>> ");
    
    let mut buf = String::new();
    stdin().read_line(&mut buf).unwrap();
    let answer: u8 = buf.trim().parse().unwrap_or(0);
    
    match answer {
        1 => {
            println!("Введите порт (0 для автоматического):");
            let mut port_str = String::new();
            stdin().read_line(&mut port_str).unwrap();
            let port: u16 = port_str.trim().parse().unwrap_or(0);
            
            match bind_recv(port) {
                Ok(listener) => handle_server(listener),
                Err(_) => println!("[ERROR] Не удалось запустить сервер"),
            }
        }
        2 => {
            println!("Введите IP адрес:");
            let mut ip = String::new();
            stdin().read_line(&mut ip).unwrap();
            
            println!("Введите порт:");
            let mut port_str = String::new();
            stdin().read_line(&mut port_str).unwrap();
            let port: u16 = port_str.trim().parse().unwrap_or(0);
            
            match connect_to_opponent(ip.trim().to_string(), port) {
                Ok(stream) => handle_connection(stream),
                Err(_) => println!("[ERROR] Не удалось подключиться"),
            }
        }
        3 => println!("Выход..."),
        _ => println!("[ERROR] Неправильный ввод"),
    }
}