use std::{collections::VecDeque, error::Error};

struct Drive {
    ram: RAM, // dirtied blocks, holding area for active blocks before the are finally written to disk
    flash_pages: FlashPages, // actually disk space
}

impl Drive {
    fn write(&mut self, bytes: &[u8; 4096], block_number: u32) -> Result<(), Box<dyn Error>> {
        match &mut self.ram.block_buffer {
            Some(buf) => {
                if buf.block_number == block_number {
                    buf.write_buffer = *bytes;
                    buf.block_number = block_number;
                } else if buf.block_number != block_number {
                    self.flush()?;
                    self.ram.block_buffer = Some(BlockBuffer {
                        write_buffer: *bytes,
                        block_number,
                    });
                }
            }
            None => {
                self.ram.block_buffer = Some(BlockBuffer {
                    write_buffer: *bytes,
                    block_number,
                })
            }
        }
        Ok(())
    }

    fn read(&self, block_number: u32) -> [u8; 4096] {
        if let Some(buf) = &self.ram.block_buffer {
            if block_number == buf.block_number {
                return buf.write_buffer;
            }
        }

        let Some(map_encoded_value) = self.ram.map[block_number as usize] else {
            unreachable!("mapped page not live")
        };

        let decoded_group = map_encoded_value / 4;
        let decoded_page = map_encoded_value % 4;

        let page = &self.flash_pages.groups[decoded_group as usize].pages[decoded_page as usize];

        let Page::Live(mem) = page else {
            return [0u8; 4096]
        };

        mem.memory
    }

    fn flush(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(buf) = &mut self.ram.block_buffer else {
            println!("nothing to flush");
            return Ok(());
        };

        if self.ram.open_group.next_free_slot >= 4 {
            let Some(grp_idx) = self.ram.free_group_queue.pop_front() else {
                return Err("disk full".into());
            };

            self.ram.open_group = OpenGroup {
                index: grp_idx,
                next_free_slot: 0,
            }
        }

        let open_group = &self.ram.open_group;

        let page = &mut self.flash_pages.groups[open_group.index as usize].pages
            [open_group.next_free_slot as usize];

        *page = Page::Live(
            PageMemory {
                spare: Spare {
                    header: Header {
                        block_number_ref: buf.block_number,
                        sequence: self.ram.next_sequence,
                    },
                },
                memory: buf.write_buffer,
            });

        let map_encoded_value = open_group.index * 4 + open_group.next_free_slot;

        // clean up and bumps
        self.ram.open_group.next_free_slot += 1;
        self.ram.next_sequence += 1;

        if let Some(old_map_encoded_value) = self.ram.map[buf.block_number as usize] {
            let decoded_group = old_map_encoded_value / 4;
            let decoded_page = old_map_encoded_value % 4;

            let old_page =
                &mut self.flash_pages.groups[decoded_group as usize].pages[decoded_page as usize];

            *old_page = Page::Garbage;
        }

        self.ram.map[buf.block_number as usize] = Some(map_encoded_value as u32);
        self.ram.block_buffer = None;

        Ok(())
    }
}

struct RAM {
    block_buffer: Option<BlockBuffer>,
    map: Vec<Option<u32>>, // the table of blocks to flash pages also known as the FLT
    free_group_queue: VecDeque<u8>,
    open_group: OpenGroup,
    next_sequence: u32, // ticks internal clock
}

struct OpenGroup {
    index: u8,
    next_free_slot: u8,
}

#[derive(Clone, Copy)]
struct BlockBuffer {
    write_buffer: [u8; 4096], // 4kb write buffer
    block_number: u32,        // id of the block ram is working on
}

struct FlashPages {
    groups: [Group; 8], // 128kb drive Heap
}

enum GroupStatus {
    Active,
    CleanUp,
}

struct Group {
    pages: [Page; 4],
    status: GroupStatus,
}

enum Page {
    UnInitialized,
    Live(PageMemory),
    Garbage,
}

struct PageMemory {
    // 4kb flash page
    spare: Spare,
    memory: [u8; 4096],
}

struct Spare {
    header: Header,
    // check bytes
}

struct Header {
    block_number_ref: u32,
    sequence: u32,
}
