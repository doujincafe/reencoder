use std::{
    error::Error,
    fs::{File, OpenOptions},
    io::{self, BufReader, BufWriter, Seek, SeekFrom, Write},
    path::Path,
};

use flac::{
    FlacEncoder,
    options::{FlacCompression, FlacEncoderParams},
};
use flac_codec::{
    decode::{FlacSampleReader, Metadata},
    metadata::{self, BlockList, Streaminfo, VorbisComment},
};

/// current flac vendor
pub const CURRENT_VENDOR: &str = "reference libFLAC 1.5.0 20250211";

type FlacWriter<'a> = BufWriter<&'a mut File>;

/// open a flac file and get its vendor string
pub fn get_vendor(path: &Path) -> Result<String, Box<dyn Error>> {
    let blocks = BlockList::open(path)?;
    if let Some(comment) = blocks.get::<VorbisComment>() {
        Ok(comment.vendor_string.clone())
    } else {
        Err(Box::from(format!(
            "{:?} does not have vorbis comments",
            path
        )))
    }
}

fn copy_blocks(source: &BlockList, target: &mut BlockList) {
    for block_ref in source.blocks() {
        use flac_codec::metadata::BlockRef::*;
        match block_ref {
            Application(block) => {
                let _ = target.insert(block.clone());
            }
            VorbisComment(block) => {
                let _ = target.insert(block.clone());
            }
            Cuesheet(block) => {
                let _ = target.insert(block.clone());
            }
            Picture(block) => {
                let _ = target.insert(block.clone());
            }
            _ => {}
        }
    }
}

#[inline]
fn set_encoder_params(streamdata: &Streaminfo) -> FlacEncoderParams {
    FlacEncoderParams {
        verify_decoded: true,
        compression: FlacCompression::Level8,
        channels: streamdata.channel_count().into(),
        sample_rate: streamdata.sample_rate(),
        bits_per_sample: streamdata.bits_per_sample(),
        total_samples_estimate: streamdata.total_samples().unwrap_or_default(),
    }
}

/// open a new flac file, create and initialize an encoder for it
fn init_encoder<'a>(
    file: &'a mut File,
    params: FlacEncoderParams,
) -> Result<FlacEncoder<'a, FlacWriter<'a>>, Box<dyn Error>> {
    let writer = BufWriter::new(file);

    let mut encoder = FlacEncoder::new(
        writer,
        Box::new(
            |writer: &mut FlacWriter, data: &[u8]| -> Result<(), io::Error> {
                writer.write_all(data)
            },
        ),
        Box::new(
            |writer: &mut FlacWriter, position: u64| -> Result<(), io::Error> {
                writer.seek(SeekFrom::Start(position))?;
                Ok(())
            },
        ),
        Box::new(|writer: &mut FlacWriter| -> Result<u64, io::Error> { writer.stream_position() }),
        &params,
    )?;

    encoder.initialize()?;

    Ok(encoder)
}

#[inline]
fn init_decoder(file: &File) -> Result<FlacSampleReader<BufReader<&File>>, flac_codec::Error> {
    FlacSampleReader::new(BufReader::new(file))
}

pub fn reencode_file(source: &Path, target: &Path) -> Result<(), Box<dyn Error>> {
    let source_file = OpenOptions::new()
        .read(true)
        .write(false)
        .create(false)
        .open(source)?;
    let mut target_file = File::create_new(target)?;

    let mut decoder = init_decoder(&source_file)?;
    let mut encoder = init_encoder(
        &mut target_file,
        set_encoder_params(decoder.metadata().streaminfo()),
    )?;

    loop {
        let buf = decoder.fill_buf()?;

        if buf.is_empty() {
            encoder.finalize();
            break;
        }

        let consumed = buf.len();
        encoder.write_interleaved_samples(buf)?;

        decoder.consume(consumed);
    }

    metadata::update_file(
        target_file,
        || File::create(target),
        |blocklist| {
            copy_blocks(decoder.metadata(), blocklist);
            Ok::<(), flac_codec::Error>(())
        },
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {

    use super::*;
    use tempfile::tempfile;

    #[test]
    fn encoder_initialization() {
        let mut file = tempfile().unwrap();
        let params = FlacEncoderParams::new();

        init_encoder(&mut file, params).unwrap();
    }

    #[test]
    fn metadata_copy() {
        use bitstream_io::{BigEndian, BitRead, BitReader};
        use flac_codec::metadata::{
            Application, BlockList, Cuesheet, Padding, Picture, SeekTable, Streaminfo,
            VorbisComment,
        };

        // streaminfo, padding and seektable should be skipped
        let mut source_metadata = BlockList::new(Streaminfo {
            minimum_block_size: 0,
            maximum_block_size: 0,
            minimum_frame_size: None,
            maximum_frame_size: None,
            sample_rate: 44100,
            channels: 1u8.try_into().unwrap(),
            bits_per_sample: 16u32.try_into().unwrap(),
            total_samples: None,
            md5: None,
        });
        source_metadata.insert(SeekTable::default());
        source_metadata.insert(Padding::default());
        // other blocks should be copied
        let vorbisdata = VorbisComment {
            vendor_string: String::from("test"),
            fields: vec![String::from("TEST=test_data")],
        };
        source_metadata.insert(vorbisdata.clone());
        let application = Application {
            id: 20,
            data: vec![2, 3, 4],
        };
        source_metadata.insert(application.clone());

        let file = "FILE \"cdimage.wav\" WAVE
  TRACK 01 AUDIO
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    INDEX 00 02:57:52
    INDEX 01 03:00:02
  TRACK 03 AUDIO
    INDEX 00 04:46:17
    INDEX 01 04:48:64
  TRACK 04 AUDIO
    INDEX 00 07:09:01
    INDEX 01 07:11:49
  TRACK 05 AUDIO
    INDEX 00 09:11:47
    INDEX 01 09:13:54
  TRACK 06 AUDIO
    INDEX 00 11:10:13
    INDEX 01 11:12:51
  TRACK 07 AUDIO
    INDEX 00 13:03:74
    INDEX 01 13:07:19
";
        let cuesheet = Cuesheet::parse(39731748, file).unwrap();
        source_metadata.insert(cuesheet.clone());

        let data: &[u8] = &[
            0x00, 0x00, 0x00, 0x03, // picture type
            0x00, 0x00, 0x00, 0x09, // media type len (9 bytes)
            0x69, 0x6d, 0x61, 0x67, 0x65, 0x2f, 0x70, 0x6e, 0x67, 0x00, 0x00, 0x00,
            0x0a, // description len (10 bytes)
            0x54, 0x65, 0x73, 0x74, 0x20, 0x49, 0x6d, 0x61, 0x67, 0x65, 0x00, 0x00, 0x00,
            0x10, // width
            0x00, 0x00, 0x00, 0x09, // height
            0x00, 0x00, 0x00, 0x18, // color depth
            0x00, 0x00, 0x00, 0x00, // color count
            0x00, 0x00, 0x00, 0x5c, // data len (92 bytes)
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x09, 0x08, 0x02, 0x00, 0x00,
            0x00, 0xb4, 0x48, 0x3b, 0x65, 0x00, 0x00, 0x00, 0x09, 0x70, 0x48, 0x59, 0x73, 0x00,
            0x00, 0x2e, 0x23, 0x00, 0x00, 0x2e, 0x23, 0x01, 0x78, 0xa5, 0x3f, 0x76, 0x00, 0x00,
            0x00, 0x0e, 0x49, 0x44, 0x41, 0x54, 0x18, 0xd3, 0x63, 0x60, 0x18, 0x05, 0x43, 0x12,
            0x00, 0x00, 0x01, 0xb9, 0x00, 0x01, 0xed, 0x78, 0x29, 0x25, 0x00, 0x00, 0x00, 0x00,
            0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];

        let mut r = BitReader::endian(data, BigEndian);
        let picture = r.parse::<Picture>().unwrap();
        source_metadata.insert(picture.clone());

        let reference_streaminfo = Streaminfo {
            minimum_block_size: 0,
            maximum_block_size: 0,
            minimum_frame_size: None,
            maximum_frame_size: None,
            sample_rate: 48000,
            channels: 1u8.try_into().unwrap(),
            bits_per_sample: 24u32.try_into().unwrap(),
            total_samples: None,
            md5: None,
        };
        let mut modified_metadata = BlockList::new(reference_streaminfo.clone());

        copy_blocks(&source_metadata, &mut modified_metadata);

        assert_ne!(source_metadata.streaminfo(), modified_metadata.streaminfo());
        assert_eq!(reference_streaminfo, modified_metadata.streaminfo().clone());
        assert!(modified_metadata.get::<SeekTable>().is_none());
        assert!(modified_metadata.get::<Padding>().is_none());
        assert_eq!(
            modified_metadata.get::<VorbisComment>().unwrap().to_owned(),
            vorbisdata
        );
        assert_eq!(
            modified_metadata.get::<Application>().unwrap().to_owned(),
            application
        );
        assert_eq!(
            modified_metadata.get::<Cuesheet>().unwrap().to_owned(),
            cuesheet
        );
        assert_eq!(
            modified_metadata.get::<Picture>().unwrap().to_owned(),
            picture
        );
    }
}
