import com.fasterxml.jackson.databind.*;
import pro.kaleert.nyagram.callback.CallbackPatternParser;
import pro.kaleert.nyagram.core.resolver.*;
import java.math.*;
import java.time.Duration;
import java.nio.file.*;

/** Original Java parsers as a local reference, without a bot or client. */
public class RuntimeBehavior {
    public static void parameters(boolean flag, Double decimal, BigInteger integer, BigDecimal precise, Duration duration) {}
    public static void main(String[] args) throws Exception {
        var mapper=new ObjectMapper();var rows=mapper.readTree(Files.readString(Path.of(args[0])));
        var parameters=RuntimeBehavior.class.getMethod("parameters",boolean.class,Double.class,BigInteger.class,BigDecimal.class,Duration.class).getParameters();
        var primitive=new PrimitiveArgumentResolver();var duration=new DurationArgumentResolver();var callbacks=new CallbackPatternParser();
        for(var row:rows) {
            var output=mapper.createObjectNode();output.put("ok",true);
            try {
                var raw=row.path("input").asText();
                switch(row.get("type").asText()) {
                    case "bool" -> output.put("value",(Boolean)primitive.resolve(null,parameters[0],raw));
                    case "double" -> output.put("value",(Double)primitive.resolve(null,parameters[1],raw));
                    case "bigint" -> output.put("value",primitive.resolve(null,parameters[2],raw).toString());
                    case "bigdecimal" -> {
                        var value=(BigDecimal)primitive.resolve(null,parameters[3],raw);
                        output.put("coefficient",value.unscaledValue().toString());output.put("scale",value.scale());
                    }
                    case "duration" -> {
                        var value=duration.resolve(null,parameters[4],raw);
                        if(value==null)output.putNull("seconds");else output.put("seconds",value.getSeconds());
                    }
                    case "callback" -> {
                        var compiled=callbacks.compile(row.get("pattern").asText());
                        output.put("matches",compiled.pattern().matcher(raw).matches());
                        output.set("variables",mapper.valueToTree(callbacks.extractVariables(compiled,raw)));
                    }
                    default -> throw new IllegalArgumentException("Unknown fixture");
                }
            } catch(Exception error) { output.removeAll();output.put("ok",false); }
            ((com.fasterxml.jackson.databind.node.ObjectNode)row).set("expected",output);
        }
        System.out.println(mapper.writeValueAsString(rows));
    }
}
