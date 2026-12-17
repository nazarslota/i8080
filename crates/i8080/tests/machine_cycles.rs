//! Checks the machine cycles the CPU records for each kind of bus access,
//! against Table 2-1 of the Intel manual.

use i8080::{Bus, Cpu, IoBus, Status};

/// Memory with a program at 0000H and ports that read `FFH`.
fn bus(program: &[u8]) -> Bus<[u8; 0x10000], Ports> {
    let mut memory = [0; 0x10000];
    memory[..program.len()].copy_from_slice(program);
    Bus { memory, io: Ports }
}

/// Ports that read `FFH` and ignore writes.
struct Ports;

impl IoBus for Ports {
    fn input(&mut self, _port: u8) -> u8 {
        0xFF
    }

    fn output(&mut self, _port: u8, _value: u8) {}
}

/// A CPU with `A` at 41H, `HL` at 2000H and `SP` at F000H.
fn cpu() -> Cpu {
    let mut cpu = Cpu::new();
    cpu.registers.a = 0x41;
    cpu.registers.set_hl(0x2000);
    cpu.registers.sp = 0xF000;
    cpu
}

/// The status, address and data of each cycle the CPU recorded.
fn cycles(cpu: &Cpu) -> Vec<(Status, u16, Option<u8>)> {
    cpu.machine_cycles()
        .iter()
        .map(|cycle| (cycle.status, cycle.address, cycle.data))
        .collect()
}

#[test]
fn mvi_fetches_opcode_then_reads_operand() {
    let mut bus = bus(&[0x3E, 0x42]); // MVI A,42H
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0x3E)),
            (Status::MEMORY_READ, 0x0001, Some(0x42)),
        ]
    );
}

#[test]
fn hlt_ends_with_halt_acknowledge_at_next_pc() {
    let mut bus = bus(&[0x76]); // HLT
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0x76)),
            (Status::HALT_ACKNOWLEDGE, 0x0001, None),
        ]
    );
}

#[test]
fn halted_step_runs_no_cycle() {
    let mut bus = bus(&[0x76]); // HLT
    let mut cpu = cpu();
    cpu.step(&mut bus);

    cpu.step(&mut bus);

    assert_eq!(cycles(&cpu), []);
}

#[test]
fn mov_m_a_writes_memory() {
    let mut bus = bus(&[0x77]); // MOV M,A
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0x77)),
            (Status::MEMORY_WRITE, 0x2000, Some(0x41)),
        ]
    );
}

#[test]
fn mov_a_m_reads_memory() {
    let mut bus = bus(&[0x7E]); // MOV A,M
    bus.memory[0x2000] = 0x55;
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0x7E)),
            (Status::MEMORY_READ, 0x2000, Some(0x55)),
        ]
    );
}

#[test]
fn pop_reads_stack() {
    let mut bus = bus(&[0xC1]); // POP B
    bus.memory[0xF000..0xF002].copy_from_slice(&[0x34, 0x12]);
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0xC1)),
            (Status::STACK_READ, 0xF000, Some(0x34)),
            (Status::STACK_READ, 0xF001, Some(0x12)),
        ]
    );
}

#[test]
fn push_writes_stack_high_byte_first() {
    let mut bus = bus(&[0xC5]); // PUSH B
    let mut cpu = cpu();
    cpu.registers.set_bc(0x1234);

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0xC5)),
            (Status::STACK_WRITE, 0xEFFF, Some(0x12)),
            (Status::STACK_WRITE, 0xEFFE, Some(0x34)),
        ]
    );
}

#[test]
fn out_puts_port_on_both_address_halves() {
    let mut bus = bus(&[0xD3, 0x10]); // OUT 10H
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0xD3)),
            (Status::MEMORY_READ, 0x0001, Some(0x10)),
            (Status::OUTPUT_WRITE, 0x1010, Some(0x41)),
        ]
    );
}

#[test]
fn in_puts_port_on_both_address_halves() {
    let mut bus = bus(&[0xDB, 0x11]); // IN 11H
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0xDB)),
            (Status::MEMORY_READ, 0x0001, Some(0x11)),
            (Status::INPUT_READ, 0x1111, Some(0xFF)),
        ]
    );
}

#[test]
fn xthl_reads_stack_then_writes_h_first() {
    let mut bus = bus(&[0xE3]); // XTHL
    bus.memory[0xF000..0xF002].copy_from_slice(&[0x34, 0x12]);
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0xE3)),
            (Status::STACK_READ, 0xF000, Some(0x34)),
            (Status::STACK_READ, 0xF001, Some(0x12)),
            (Status::STACK_WRITE, 0xF001, Some(0x20)),
            (Status::STACK_WRITE, 0xF000, Some(0x00)),
        ]
    );
}

#[test]
fn call_takes_five_cycles() {
    let mut bus = bus(&[0xCD, 0x00, 0x30]); // CALL 3000H
    let mut cpu = cpu();

    cpu.step(&mut bus);

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INSTRUCTION_FETCH, 0x0000, Some(0xCD)),
            (Status::MEMORY_READ, 0x0001, Some(0x00)),
            (Status::MEMORY_READ, 0x0002, Some(0x30)),
            (Status::STACK_WRITE, 0xEFFF, Some(0x00)),
            (Status::STACK_WRITE, 0xEFFE, Some(0x03)),
        ]
    );
}

#[test]
fn interrupt_acknowledges_at_pc_then_pushes_it() {
    let mut bus = bus(&[0xFB, 0x00]); // EI; NOP
    let mut cpu = cpu();
    cpu.step(&mut bus);
    cpu.step(&mut bus);

    cpu.interrupt(&mut bus, || 0xFF); // RST 7

    assert_eq!(
        cycles(&cpu),
        [
            (Status::INTERRUPT_ACKNOWLEDGE, 0x0002, Some(0xFF)),
            (Status::STACK_WRITE, 0xEFFF, Some(0x00)),
            (Status::STACK_WRITE, 0xEFFE, Some(0x02)),
        ]
    );
}

#[test]
fn interrupt_while_halted_adds_hlta() {
    let mut bus = bus(&[0xFB, 0x76]); // EI; HLT
    let mut cpu = cpu();
    cpu.step(&mut bus);
    cpu.step(&mut bus);

    cpu.interrupt(&mut bus, || 0xFF); // RST 7

    assert_eq!(
        cycles(&cpu)[0],
        (Status::INTERRUPT_ACKNOWLEDGE_WHILE_HALT, 0x0002, Some(0xFF))
    );
}

#[test]
fn interrupt_reads_later_bytes_in_memory_read_cycles() {
    let mut bus = bus(&[0xFB, 0x00]); // EI; NOP
    let mut cpu = cpu();
    cpu.step(&mut bus);
    cpu.step(&mut bus);
    let mut call = [0xCD, 0x00, 0x30].into_iter(); // CALL 3000H

    cpu.interrupt(&mut bus, || call.next().unwrap_or(0x00));

    assert_eq!(
        cycles(&cpu)[..3],
        [
            (Status::INTERRUPT_ACKNOWLEDGE, 0x0002, Some(0xCD)),
            (Status::MEMORY_READ, 0x0002, Some(0x00)),
            (Status::MEMORY_READ, 0x0002, Some(0x30)),
        ]
    );
}

#[test]
fn refused_interrupt_keeps_last_step_cycles() {
    let mut bus = bus(&[0x00]); // NOP
    let mut cpu = cpu();
    cpu.step(&mut bus);

    let accepted = cpu.interrupt(&mut bus, || 0xFF); // INTE is clear

    assert_eq!(accepted, None);
    assert_eq!(
        cycles(&cpu),
        [(Status::INSTRUCTION_FETCH, 0x0000, Some(0x00))]
    );
}
